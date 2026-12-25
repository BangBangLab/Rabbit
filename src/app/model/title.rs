//! Derive a clean, portable default filename stem from an unsaved document's
//! leading content without unbounded scanning on the UI thread.
use pulldown_cmark::{BrokenLink, Event, LinkType, Options, Parser, Tag, TagEnd};
use rabbit_markdown::{
    buffer::Buffer,
    media::portable_component,
    syntax::{Prefix, Style, content_lead, contents, heading_parts, math_marks},
};
use std::borrow::Cow;
use unicode_segmentation::UnicodeSegmentation;

const MAX_SCAN_BYTES: usize = 128 * 1024;
const MAX_SCAN_LINES: usize = 256;
const MAX_GRAPHEMES: usize = 56;
// Leave room for `-{scope}.{ext}` suffixes within 255-byte filesystems and
// bundle's 240-byte component cap.
const MAX_STEM_BYTES: usize = 200;

#[derive(Clone, Copy)]
enum MathBlock {
    Dollars,
    Brackets,
    DoubleBrackets,
}

impl MathBlock {
    fn open(trimmed: &str) -> Option<Self> {
        match trimmed {
            "$$" => Some(Self::Dollars),
            r"\[" => Some(Self::Brackets),
            r"\\[" => Some(Self::DoubleBrackets),
            _ => None,
        }
    }

    fn closes(self, trimmed: &str) -> bool {
        match self {
            Self::Dollars => trimmed == "$$",
            Self::Brackets => trimmed == r"\]",
            Self::DoubleBrackets => trimmed == r"\\]",
        }
    }
}

pub(super) fn suggest(buf: &Buffer) -> Option<String> {
    if buf.is_empty() {
        return None;
    }
    let mut pos = skip_yaml_frontmatter(buf);
    let mut scanned_lines = 0usize;
    let mut skip_soft_line = false;
    let mut fence: Option<(u8, usize)> = None;
    let mut math_block: Option<MathBlock> = None;
    let mut in_html_comment = false;
    let mut in_table = false;

    while pos < buf.len() && pos < MAX_SCAN_BYTES && scanned_lines < MAX_SCAN_LINES {
        let line = buf.line_from(pos);
        let next = (!line.is_last() && line.next > pos).then_some(line.next);
        if skip_soft_line {
            skip_soft_line = line.soft;
            match next {
                Some(n) => {
                    pos = n;
                    continue;
                }
                None => break,
            }
        }
        scanned_lines += 1;
        if line.soft {
            skip_soft_line = true;
        }
        let raw = if pos == 0 {
            line.text.trim_start_matches('\u{feff}')
        } else {
            line.text.as_str()
        };
        let trimmed = raw.trim();

        if let Some((ch, len)) = fence {
            if closes_fence(trimmed, ch, len) {
                fence = None;
            }
        } else if let Some(kind) = math_block {
            if kind.closes(trimmed) {
                math_block = None;
            }
        } else if in_html_comment {
            if let Some((_, after)) = raw.split_once("-->") {
                in_html_comment = false;
                if let Some(title) = extract_line(after, line.soft) {
                    return Some(title);
                }
            }
        } else if trimmed.is_empty() {
            in_table = false;
        } else if let Some(open) = opens_fence(trimmed) {
            in_table = false;
            fence = Some(open);
        } else if let Some(open) = MathBlock::open(trimmed) {
            in_table = false;
            math_block = Some(open);
        } else if in_table {
            if !trimmed.contains('|') {
                in_table = false;
                if let Some(title) = extract_candidate(raw, line.soft, &mut in_html_comment) {
                    return Some(title);
                }
            }
        } else if trimmed.contains('|')
            && !line.soft
            && next
                .is_some_and(|n| n < MAX_SCAN_BYTES && is_table_separator(&buf.line_from(n).text))
        {
            in_table = true;
        } else if let Some(title) = extract_candidate(raw, line.soft, &mut in_html_comment) {
            return Some(title);
        }

        match next {
            Some(n) => pos = n,
            None => break,
        }
    }
    None
}

fn extract_candidate(raw: &str, soft: bool, in_html_comment: &mut bool) -> Option<String> {
    if let Some(pos) = find_html_comment_outside_code(raw)
        && !raw[pos + 4..].contains("-->")
    {
        *in_html_comment = true;
        return extract_line(&raw[..pos], false);
    }
    extract_line(raw, soft)
}

fn find_html_comment_outside_code(s: &str) -> Option<usize> {
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'`' => {
                let n = b[i..].iter().take_while(|&&c| c == b'`').count();
                i += n;
                while let Some(rel) = memchr::memchr(b'`', &b[i..]) {
                    i += rel;
                    let m = b[i..].iter().take_while(|&&c| c == b'`').count();
                    i += m;
                    if m == n {
                        break;
                    }
                }
            }
            b'\\' if i + 1 < b.len() => i += 2,
            b'<' if b[i..].starts_with(b"<!--") => return Some(i),
            _ => i += 1,
        }
    }
    None
}

fn skip_yaml_frontmatter(buf: &Buffer) -> usize {
    let first = buf.line_from(0);
    if first.soft || first.text.trim_start_matches('\u{feff}').trim() != "---" || first.is_last() {
        return 0;
    }
    let mut pos = first.next;
    let mut has_key = false;
    let mut lines = 0usize;
    while pos < buf.len() && pos < MAX_SCAN_BYTES && lines < MAX_SCAN_LINES {
        let line = buf.line_from(pos);
        lines += 1;
        let trimmed = line.text.trim();
        if !line.soft && matches!(trimmed, "---" | "...") {
            return if has_key {
                if line.is_last() { buf.len() } else { line.next }
            } else {
                0
            };
        }
        if !trimmed.is_empty()
            && !trimmed.starts_with('#')
            && !line.text.starts_with([' ', '\t'])
            && !trimmed.starts_with("- ")
        {
            if is_yaml_key_line(&line.text) {
                has_key = true;
            } else {
                return 0;
            }
        }
        if line.is_last() || line.next <= pos {
            break;
        }
        pos = line.next;
    }
    0
}

fn is_yaml_key_line(line: &str) -> bool {
    let Some((key, rest)) = line.split_once(':') else {
        return false;
    };
    !key.is_empty()
        && key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
        && (rest.is_empty() || rest.starts_with([' ', '\t']))
}

fn opens_fence(trimmed: &str) -> Option<(u8, usize)> {
    let first = *trimmed.as_bytes().first()?;
    if !matches!(first, b'`' | b'~') {
        return None;
    }
    let len = trimmed.bytes().take_while(|&b| b == first).count();
    if len < 3 {
        return None;
    }
    if first == b'`' && trimmed[len..].contains('`') {
        return None;
    }
    Some((first, len))
}

fn closes_fence(trimmed: &str, ch: u8, min_len: usize) -> bool {
    let len = trimmed.bytes().take_while(|&b| b == ch).count();
    len >= min_len && trimmed[len..].trim().is_empty()
}

fn is_table_separator(line: &str) -> bool {
    let trimmed = line.trim();
    !trimmed.is_empty()
        && trimmed.contains('-')
        && trimmed.contains('|')
        && trimmed
            .bytes()
            .all(|b| matches!(b, b'|' | b'-' | b':' | b' ' | b'\t'))
}

fn extract_line(raw: &str, soft: bool) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || contents(trimmed) {
        return None;
    }
    let cl = content_lead(raw);
    if cl.lead.kind == Prefix::Rule {
        return None;
    }
    let inline_only = cl.lead.kind != Prefix::Plain;
    let body = match cl.lead.kind {
        Prefix::Heading(_) => heading_parts(&raw[cl.lead.body..]).0.trim(),
        Prefix::Plain => raw[cl.start..].trim(),
        _ => raw[cl.lead.body..].trim(),
    };
    if body.is_empty() || contents(body) {
        return None;
    }
    let body = if soft {
        strip_unclosed_media_tail(body)
    } else {
        body
    };
    if body.trim().is_empty() {
        return None;
    }
    let prepared = prepare_inline(body);
    if prepared.trim().is_empty() {
        return None;
    }
    parse_inline_title(&prepared, inline_only)
}

/// When a physical line was soft-wrapped at 4 KiB, strip any trailing unclosed
/// `![...` / `[![...` / `<img...` construct so truncated base64 URIs do not
/// leak into the suggested filename.
fn strip_unclosed_media_tail(s: &str) -> &str {
    let bytes = s.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'`' => {
                let n = bytes[i..].iter().take_while(|&&b| b == b'`').count();
                i += n;
                while let Some(rel) = memchr::memchr(b'`', &bytes[i..]) {
                    i += rel;
                    let m = bytes[i..].iter().take_while(|&&b| b == b'`').count();
                    i += m;
                    if m == n {
                        break;
                    }
                }
            }
            b'\\' if i + 1 < bytes.len() => i += 2,
            b'[' if bytes[i..].starts_with(b"[![") => {
                if let Some(end) = skip_image_or_badge(&s[i..], true) {
                    i += end;
                } else {
                    return &s[..i];
                }
            }
            b'!' if bytes[i..].starts_with(b"![") => {
                if let Some(end) = skip_image_or_badge(&s[i..], false) {
                    i += end;
                } else {
                    return &s[..i];
                }
            }
            b'<' if starts_img_tag(&s[i..]) => {
                if let Some(rel) = memchr::memchr(b'>', &bytes[i + 4..]) {
                    i += 4 + rel + 1;
                } else {
                    return &s[..i];
                }
            }
            _ => i += 1,
        }
    }
    s
}

fn starts_img_tag(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() >= 4
        && b[0] == b'<'
        && b[1..4].eq_ignore_ascii_case(b"img")
        && b.get(4)
            .is_none_or(|c| c.is_ascii_whitespace() || matches!(c, b'/' | b'>'))
}

fn skip_bracketed(s: &str, open: usize) -> Option<usize> {
    let b = s.as_bytes();
    let mut depth = 0usize;
    let mut i = open;
    while i < b.len() {
        match b[i] {
            b'\\' if i + 1 < b.len() => i += 2,
            b'[' => {
                depth += 1;
                i += 1;
            }
            b']' => {
                depth -= 1;
                i += 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => i += 1,
        }
    }
    None
}

fn skip_paren_dest(s: &str, open: usize) -> Option<usize> {
    let b = s.as_bytes();
    if b.get(open) != Some(&b'(') {
        return None;
    }
    let mut depth = 0usize;
    let mut i = open;
    while i < b.len() {
        match b[i] {
            b'\\' if i + 1 < b.len() => i += 2,
            b'(' => {
                depth += 1;
                i += 1;
            }
            b')' => {
                depth -= 1;
                i += 1;
                if depth == 0 {
                    return Some(i);
                }
            }
            _ => i += 1,
        }
    }
    None
}

fn skip_image_or_badge(s: &str, badge: bool) -> Option<usize> {
    let after_alt = if badge {
        skip_bracketed(s, 0)?
    } else {
        skip_bracketed(s, 1)?
    };
    match s.as_bytes().get(after_alt) {
        Some(b'(') => skip_paren_dest(s, after_alt),
        Some(b'[') => skip_bracketed(s, after_alt),
        _ => Some(after_alt),
    }
}

/// Remove Rabbit display-math spans, protect inline TeX from emphasis parsing,
/// and wrap unescaped spaces in inline image paths so CommonMark recognizes
/// them as images rather than leaking `(filename with spaces.png)`.
fn prepare_inline(body: &str) -> Cow<'_, str> {
    let after_math = rewrite_math(body);
    wrap_spaced_image_urls(after_math)
}

fn rewrite_math(body: &str) -> Cow<'_, str> {
    let marks = math_marks(body);
    if marks.is_empty() {
        return Cow::Borrowed(body);
    }
    let mut out = String::with_capacity(body.len());
    let mut from = 0;
    for m in marks {
        if m.whole.start < from {
            continue;
        }
        out.push_str(&body[from..m.whole.start]);
        if matches!(m.style, Style::Math { display: false }) {
            let inner = &body[m.inner.clone()];
            let ticks = longest_backtick_run(inner) + 1;
            for _ in 0..ticks {
                out.push('`');
            }
            if inner.starts_with('`') || inner.ends_with('`') || inner.starts_with(' ') {
                out.push(' ');
                out.push_str(inner);
                out.push(' ');
            } else {
                out.push_str(inner);
            }
            for _ in 0..ticks {
                out.push('`');
            }
        } else if !out.is_empty() {
            out.push(' ');
        }
        from = m.whole.end;
    }
    out.push_str(&body[from..]);
    Cow::Owned(out)
}

fn longest_backtick_run(s: &str) -> usize {
    let mut best = 0;
    let mut cur = 0;
    for b in s.bytes() {
        if b == b'`' {
            cur += 1;
            best = best.max(cur);
        } else {
            cur = 0;
        }
    }
    best
}

fn wrap_spaced_image_urls<'a>(input: Cow<'a, str>) -> Cow<'a, str> {
    if !input.contains("![") || !input.contains("](") {
        return input;
    }
    let s = input.as_ref();
    let bytes = s.as_bytes();
    let mut out: Option<String> = None;
    let mut copied = 0;
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'`' => {
                let n = bytes[i..].iter().take_while(|&&b| b == b'`').count();
                i += n;
                while let Some(rel) = memchr::memchr(b'`', &bytes[i..]) {
                    i += rel;
                    let m = bytes[i..].iter().take_while(|&&b| b == b'`').count();
                    i += m;
                    if m == n {
                        break;
                    }
                }
            }
            b'\\' if i + 1 < bytes.len() => i += 2,
            b'!' if bytes[i..].starts_with(b"![") => {
                let Some(after_alt) = skip_bracketed(s, i + 1) else {
                    i += 2;
                    continue;
                };
                if bytes.get(after_alt) == Some(&b'(')
                    && let Some(end) = skip_paren_dest(s, after_alt)
                {
                    let inner = &s[after_alt + 1..end - 1];
                    let trimmed = inner.trim();
                    if trimmed.contains(' ')
                        && !trimmed.starts_with('<')
                        && !trimmed.contains(['<', '>', '"', '\''])
                    {
                        let buf = out.get_or_insert_with(|| String::with_capacity(s.len() + 4));
                        buf.push_str(&s[copied..after_alt + 1]);
                        buf.push('<');
                        buf.push_str(trimmed);
                        buf.push('>');
                        copied = end - 1;
                    }
                    i = end;
                    continue;
                }
                i += 2;
            }
            _ => i += 1,
        }
    }
    match out {
        Some(mut buf) => {
            buf.push_str(&s[copied..]);
            Cow::Owned(buf)
        }
        None => input,
    }
}

fn parse_inline_title(line: &str, inline_only: bool) -> Option<String> {
    let options =
        Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS | Options::ENABLE_OLD_FOOTNOTES;
    let trimmed_line = line.trim();
    // Prepend a harmless prefix after stripping a block lead (`# `, `- `, etc.)
    // so CommonMark does not re-parse `# 1. Title` or `# <div>Title</div>` as a
    // second block construct.
    let source: Cow<'_, str> = if inline_only {
        Cow::Owned(format!("x {trimmed_line}"))
    } else {
        Cow::Borrowed(line)
    };
    let resolve_refs = |broken: BrokenLink<'_>| {
        let raw = source.get(broken.span)?;
        let should_resolve = matches!(broken.link_type, LinkType::Reference | LinkType::Collapsed)
            || (broken.link_type == LinkType::Shortcut
                && raw == trimmed_line
                && raw.starts_with("!["));
        should_resolve.then(|| ("".into(), "".into()))
    };
    let mut skip_depth = 0usize;
    let mut skipped_links = Vec::new();
    let mut candidate = String::new();
    let mut strip_sentinel = inline_only;
    let mut flush = |candidate: &mut String| -> Option<String> {
        let text = std::mem::take(candidate);
        let body = if strip_sentinel {
            strip_sentinel = false;
            text.strip_prefix("x ")
                .or_else(|| text.strip_prefix('x'))
                .unwrap_or(&text)
        } else {
            &text
        };
        let trimmed = body.trim();
        if trimmed.is_empty() || contents(trimmed) {
            return None;
        }
        sanitize_stem(trimmed)
    };
    for event in Parser::new_with_broken_link_callback(&source, options, Some(resolve_refs)) {
        match event {
            Event::Start(Tag::Image { .. } | Tag::FootnoteDefinition(_) | Tag::HtmlBlock) => {
                skip_depth += 1;
            }
            Event::Start(Tag::Link { link_type, .. }) => {
                let skip = matches!(link_type, LinkType::Autolink | LinkType::Email);
                skipped_links.push(skip);
                if skip {
                    skip_depth += 1;
                }
            }
            Event::End(TagEnd::Image) => {
                skip_depth = skip_depth.saturating_sub(1);
                if skip_depth == 0 && !candidate.is_empty() {
                    candidate.push(' ');
                }
            }
            Event::End(TagEnd::FootnoteDefinition | TagEnd::HtmlBlock) => {
                skip_depth = skip_depth.saturating_sub(1);
            }
            Event::End(TagEnd::Link) => {
                if skipped_links.pop() == Some(true) {
                    skip_depth = skip_depth.saturating_sub(1);
                    if skip_depth == 0 && !candidate.is_empty() {
                        candidate.push(' ');
                    }
                }
            }
            Event::SoftBreak | Event::HardBreak => {
                if skip_depth == 0
                    && let Some(title) = flush(&mut candidate)
                {
                    return Some(title);
                }
            }
            Event::InlineHtml(html) if skip_depth == 0 => {
                if is_html_br(&html) {
                    if let Some(title) = flush(&mut candidate) {
                        return Some(title);
                    }
                } else if starts_img_tag(html.trim()) && !candidate.is_empty() {
                    candidate.push(' ');
                }
            }
            Event::Text(text) | Event::Code(text) if skip_depth == 0 => {
                candidate.push_str(&text);
            }
            _ => {}
        }
    }
    flush(&mut candidate)
}

fn is_html_br(html: &str) -> bool {
    let s = html.trim();
    let Some(inner) = s.strip_prefix('<').and_then(|s| s.strip_suffix('>')) else {
        return false;
    };
    let inner = inner.trim_end().strip_suffix('/').unwrap_or(inner).trim();
    inner.len() >= 2
        && inner.as_bytes()[..2].eq_ignore_ascii_case(b"br")
        && inner
            .as_bytes()
            .get(2)
            .is_none_or(|b| b.is_ascii_whitespace())
}

fn is_invisible_format(c: char) -> bool {
    matches!(
        c,
        '\u{00ad}'
            | '\u{061c}'
            | '\u{200b}'
            | '\u{200e}'
            | '\u{200f}'
            | '\u{202a}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}'
            | '\u{feff}'
    )
}

fn sanitize_stem(raw: &str) -> Option<String> {
    let mut cleaned = String::with_capacity(raw.len().min(MAX_STEM_BYTES));
    let mut space = false;
    for c in raw.chars() {
        if c.is_whitespace() {
            space = !cleaned.is_empty();
            continue;
        }
        if c.is_control() || is_invisible_format(c) || r#"\/:*?"<>|"#.contains(c) {
            continue;
        }
        if cleaned.is_empty() && c == '.' {
            continue;
        }
        if space {
            cleaned.push(' ');
            space = false;
        }
        cleaned.push(c);
    }
    let mut capped = String::with_capacity(cleaned.len().min(MAX_STEM_BYTES));
    for (count, g) in cleaned.graphemes(true).enumerate() {
        if count >= MAX_GRAPHEMES || capped.len() + g.len() > MAX_STEM_BYTES {
            break;
        }
        capped.push_str(g);
    }
    let trimmed = capped.trim_matches(|c: char| c.is_whitespace() || c == '.');
    if trimmed.is_empty()
        || trimmed
            .chars()
            .all(|c| matches!(c, '\u{200c}' | '\u{200d}'))
        || !portable_component(trimmed)
    {
        None
    } else {
        Some(trimmed.to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::super::Tab;
    use crate::app::i18n::Language;
    use std::path::PathBuf;

    fn unsaved(text: &str) -> Tab {
        let mut tab = Tab::blank(1);
        tab.edit.insert(text);
        tab
    }

    #[test]
    fn skips_pasted_images_badges_and_oversized_data_uris() {
        let _zh = Language::Zh.enter();
        assert_eq!(
            unsaved("![图片](rabbit-assets/image-uxwaiH.png)\n").template("md"),
            "未命名.md"
        );
        assert_eq!(
            unsaved("![图片](rabbit-assets/image-uxwaiH.png)\n\n# 会议纪要\n").template("md"),
            "会议纪要.md"
        );
        assert_eq!(
            unsaved("![封面](cover.png) 产品说明\n").template("md"),
            "产品说明.md"
        );
        assert_eq!(
            unsaved("[![图片](a.png)](https://example.com)\n\n正文第一行\n第二行").template("md"),
            "正文第一行.md"
        );
        assert_eq!(
            unsaved("[![img](a.png)][ref]\n\n# 徽章后的标题\n").template("md"),
            "徽章后的标题.md"
        );
        assert_eq!(
            unsaved("[![img][a]][b]\n\n# 嵌套引用徽章\n").template("md"),
            "嵌套引用徽章.md"
        );
        assert_eq!(
            unsaved("![图片][ref]\n\n[第1章] 需求分析\n").template("md"),
            "[第1章] 需求分析.md"
        );
        assert_eq!(
            unsaved("![图片][]\n\n![独行图]\n\n# 标题\n").template("md"),
            "标题.md"
        );
        assert_eq!(unsaved("Hello![tag]\n").template("md"), "Hello![tag].md");
        assert_eq!(
            unsaved("![截图](Screenshot 2026-01-01.png)\n\n# 空格路径图\n").template("md"),
            "空格路径图.md"
        );
        assert_eq!(
            unsaved("![a](foo(1).png)\n![b](<bar baz.png>)\n![![in](1.png)](2.png)\n# 标题\n")
                .template("md"),
            "标题.md"
        );

        let huge_image = format!(
            "![图片](data:image/png;base64,{})\n\n# 截图后的标题\n",
            "A".repeat(6000)
        );
        assert_eq!(unsaved(&huge_image).template("md"), "截图后的标题.md");

        let offset_huge = format!(
            "\n![图片](data:image/png;base64,{})\n\n# 空行后的大图标题\n",
            "A".repeat(8150)
        );
        assert_eq!(unsaved(&offset_huge).template("md"), "空行后的大图标题.md");

        let quoted_huge = format!(
            "> ![图](data:image/png;base64,{})\n\n# 引用大图后\n",
            "A".repeat(6000)
        );
        assert_eq!(unsaved(&quoted_huge).template("md"), "引用大图后.md");

        let html_huge = format!(
            "<img src=\"data:image/png;base64,{}\">\n\n# HTML大图后\n",
            "A".repeat(6000)
        );
        assert_eq!(unsaved(&html_huge).template("md"), "HTML大图后.md");

        let long_prose_with_icon = format!("![图标](icon.png) 正文开头{}", "甲".repeat(5000));
        assert_eq!(
            unsaved(&long_prose_with_icon).template("md"),
            format!("正文开头{}.md", "甲".repeat(52))
        );

        let multi_mb_plain = format!("百万单行{}", "x".repeat(1_000_000));
        assert_eq!(
            unsaved(&multi_mb_plain).template("md"),
            format!("百万单行{}.md", "x".repeat(52))
        );

        let multi_mb_image = format!("![巨图](data:image/png;base64,{})", "A".repeat(500_000));
        assert_eq!(unsaved(&multi_mb_image).template("md"), "未命名.md");
    }

    #[test]
    fn handles_yaml_rules_html_code_tables_and_math_accurately() {
        let _zh = Language::Zh.enter();
        assert_eq!(
            unsaved("---\ntitle: ignore\ndate: 2026-12-25\n---\n\n# 真正标题\n").template("md"),
            "真正标题.md"
        );
        let long_yaml = format!(
            "---\n{}---\n\n# 长前言后的标题\n",
            "tag: value\n".repeat(80)
        );
        assert_eq!(unsaved(&long_yaml).template("md"), "长前言后的标题.md");

        assert_eq!(
            unsaved("---\n# 标题\n\n正文\n---\n").template("md"),
            "标题.md"
        );
        assert_eq!(
            unsaved("---\n会议纪要\n---\n").template("md"),
            "会议纪要.md"
        );
        assert_eq!(unsaved("---\n# 标题\n...\n").template("md"), "标题.md");
        assert_eq!(
            unsaved("![图](a.png)\n\n---\n# 文中分割线标题\n---\n").template("md"),
            "文中分割线标题.md"
        );
        assert_eq!(
            unsaved("---\n# 未闭合前言\n").template("md"),
            "未闭合前言.md"
        );

        assert_eq!(
            unsaved("<img src=\"a.png\">\n# 紧跟图片的标题\n").template("md"),
            "紧跟图片的标题.md"
        );
        assert_eq!(
            unsaved("<!--\n多行注释\n-->\n# 注释后标题\n").template("md"),
            "注释后标题.md"
        );
        assert_eq!(unsaved("```rust\n# 注释\n").template("md"), "未命名.md");
        assert_eq!(
            unsaved("| 姓名 | 年龄 |\n| --- | --- |\n| 张三 | 20 |\n\n# 表格后标题\n")
                .template("md"),
            "表格后标题.md"
        );
        assert_eq!(
            unsaved("```rust\nfn main() {}\n```\n\n<!-- note -->\n[TOC]\n---\n$$E = mc^2$$\n$$\nx^2\n$$\n\\[a+b\\]\n<img src=\"a.png\">\n<https://example.com>\n<user@example.com>\n[^1]: 脚注定义\n\n- [x] 第一项\n  - 子项\n")
                .template("md"),
            "第一项.md"
        );

        assert_eq!(
            unsaved("价格 $10-$20 说明").template("md"),
            "价格 $10-$20 说明.md"
        );
        assert_eq!(
            unsaved("# $a_1 + b_2$ 推导").template("md"),
            "a_1 + b_2 推导.md"
        );
        assert_eq!(
            unsaved(&format!("{}# 多空行标题\n", "\n".repeat(100))).template("md"),
            "多空行标题.md"
        );
        assert_eq!(
            unsaved("    首行缩进正文\n").template("md"),
            "首行缩进正文.md"
        );
    }

    #[test]
    fn strips_inline_syntax_and_sanitizes_portable_filenames() {
        let _zh = Language::Zh.enter();
        assert_eq!(
            unsaved("# **项目计划** ([v2](https://example.com)) {#plan}\n").template("md"),
            "项目计划 (v2).md"
        );
        assert_eq!(unsaved("# C# 入门 ###\n").template("md"), "C# 入门.md");
        assert_eq!(unsaved("# 1. 项目概述\n").template("md"), "1. 项目概述.md");
        assert_eq!(
            unsaved("# 2026. 年度总结\n").template("md"),
            "2026. 年度总结.md"
        );
        assert_eq!(unsaved("# - 变更说明\n").template("md"), "- 变更说明.md");
        assert_eq!(unsaved("# <div>标题</div>\n").template("md"), "标题.md");
        assert_eq!(unsaved("# ~~~foo~~~\n").template("md"), "~~~foo~~~.md");
        assert_eq!(
            unsaved("# 如何使用 `<!--` 注释\n").template("md"),
            "如何使用 !-- 注释.md"
        );
        assert_eq!(unsaved("# 👩‍💻 研发周报\n").template("md"), "👩‍💻 研发周报.md");
        assert_eq!(
            unsaved("\u{200d}\n\n# 正常标题\n").template("md"),
            "正常标题.md"
        );
        let many_zwj = "👨\u{200d}👩\u{200d}👧\u{200d}👦".repeat(56);
        let zwj_name = unsaved(&many_zwj).template("md");
        assert!(zwj_name.ends_with(".md"));
        assert!(zwj_name.len() - 3 <= super::MAX_STEM_BYTES);
        assert!(zwj_name.starts_with("👨\u{200d}👩\u{200d}👧\u{200d}👦"));
        assert_eq!(
            unsaved("#123 Bug Report\n").template("md"),
            "#123 Bug Report.md"
        );
        assert_eq!(unsaved("# 标题[^1]\n").template("md"), "标题.md");
        assert_eq!(unsaved("[项目文档][doc]\n").template("md"), "项目文档.md");
        assert_eq!(unsaved("<b>粗体标题</b>\n").template("md"), "粗体标题.md");
        assert_eq!(unsaved("第一行<br  />第二行").template("md"), "第一行.md");
        assert_eq!(
            unsaved("foo<img src=\"a.png\">bar").template("md"),
            "foo bar.md"
        );
        assert_eq!(unsaved("# 第一章\t概述\n").template("md"), "第一章 概述.md");
        assert_eq!(
            unsaved("\u{200b}\n\n# 零宽后标题\n").template("md"),
            "零宽后标题.md"
        );
        assert_eq!(
            unsaved("\u{feff}# 带BOM标题\n").template("md"),
            "带BOM标题.md"
        );
        assert_eq!(unsaved("标题\u{202e}安全").template("md"), "标题安全.md");
        assert_eq!(
            unsaved("v1.0.6 发布说明").template("pdf"),
            "v1.0.6 发布说明.pdf"
        );
        assert_eq!(unsaved("v1.0.6").template("pdf"), "v1.0.6.pdf");
        assert_eq!(unsaved("为什么:A/B?").template("md"), "为什么AB.md");
        assert_eq!(unsaved("为什么：说明").template("md"), "为什么：说明.md");

        for reserved in [
            "...", "CON", "nul.txt", "CONIN$", "CONOUT$", "COM0", "LPT0", "COM¹", "LPT²",
            "CON .txt", ".CON",
        ] {
            assert_eq!(unsaved(reserved).template("md"), "未命名.md", "{reserved}");
        }

        let long = format!("{}.后半段", "甲".repeat(55));
        assert_eq!(
            unsaved(&long).template("md"),
            format!("{}.md", "甲".repeat(55))
        );
        let combining = format!("{}e\u{0301}tail", "a".repeat(55));
        assert_eq!(
            unsaved(&combining).template("md"),
            format!("{}e\u{0301}.md", "a".repeat(55))
        );
    }

    #[test]
    fn preserves_localized_fallbacks_and_existing_tab_titles() {
        {
            let _zh = Language::Zh.enter();
            let mut second = Tab::blank(2);
            second.edit.insert("![图](rabbit-assets/image-1.png)\n");
            assert_eq!(second.template("md"), "未命名 2.md");
            assert_eq!(second.template("pdf"), "未命名 2.pdf");
        }
        {
            let _en = Language::En.enter();
            assert_eq!(
                unsaved("![pic](rabbit-assets/image-1.png)\n").template("md"),
                "Untitled.md"
            );
            assert_eq!(
                unsaved("![pic](rabbit-assets/image-1.png)\n").template("pdf"),
                "Untitled.pdf"
            );
        }
        let guide = Tab::guide();
        assert_eq!(guide.template("pdf"), "快速入门.pdf");

        let mut saved = unsaved("# 新标题\n");
        saved.file = Some(PathBuf::from("notes.md"));
        saved.title = "notes.md".into();
        assert_eq!(saved.template("html"), "notes.html");

        let mut imported = unsaved("# 新标题\n");
        imported.original = Some(PathBuf::from("report.docx"));
        imported.title = "report.md".into();
        assert_eq!(imported.template("md"), "report.md");
    }
}
