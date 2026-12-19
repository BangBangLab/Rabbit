use super::{safe_link, word_cleanup};
use crate::assets::Resolver;
use crate::{media, storage, syntax};
use anyhow::{Context, Result};
use htmd::element_handler::{Element, HandlerResult, Handlers};
mod blocks;
mod mathml;
mod tables;

pub(super) fn read(data: &[u8]) -> Result<String> {
    use regex::Regex;
    use std::sync::LazyLock;
    static CHARSET: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"(?i)<meta\s+[^>]{0,512}?charset\s*=\s*['"]?([a-zA-Z0-9_-]+)"#).unwrap()
    });
    let sample = String::from_utf8_lossy(&data[..data.len().min(16384)]);
    let encoding = CHARSET
        .captures(&sample)
        .and_then(|c| encoding_rs::Encoding::for_label(c[1].as_bytes()));
    let html = if let Some(enc) = encoding
        && encoding_rs::Encoding::for_bom(data).is_none()
    {
        enc.decode_without_bom_handling_and_without_replacement(data)
            .context("网页声明的字符集无法解码此文件")?
            .into_owned()
    } else {
        storage::decode(data)?.0
    };
    parse(&html, false)
}

pub(super) fn parse(html: &str, fragment: bool) -> Result<String> {
    use htmd::options::{BulletListMarker, NestingDepthLimit, Options};
    let options = Options {
        bullet_list_marker: BulletListMarker::Dash,
        ul_bullet_spacing: 1,
        pad_table_cells: false,
        nesting_depth_limit: NestingDepthLimit::Error(192),
        bare_pre_as_code_block: true,
        ..Default::default()
    };
    let md = htmd::HtmlToMarkdown::builder()
        .options(options)
        .skip_tags(vec![
            "style", "noscript", "head", "iframe", "object", "template",
        ])
        .add_handler(
            vec![
                "input",
                "mark",
                "sup",
                "sub",
                "math",
                "script",
                "img",
                "span",
                "div",
                "pre",
                "del",
                "s",
                "strike",
                "table",
                "a",
                "h1",
                "h2",
                "h3",
                "h4",
                "h5",
                "h6",
                "p",
                "b",
                "hr",
                "u",
                "section",
                "figcaption",
                "nav",
            ],
            if fragment { pasted } else { rich },
        )
        .build()
        .convert(html)
        .context("HTML 转换失败")?;
    Ok(word_cleanup(&md))
}

// Clipboard fragments have no trusted base URL. Never turn an external
// application's local image paths into references below the current note.
fn pasted(h: &dyn Handlers, e: &Element) -> Option<HandlerResult> {
    let node = e.node;
    if e.tag == "img" && node.attr("data-rabbit-math").is_none() {
        let src = node.attr("src")?;
        if !src.starts_with("data:image/") && !safe_link(&src) {
            return node.attr("alt").map(|s| s.to_string().into());
        }
    }
    if e.tag == "a" && !node.attr("href").is_some_and(|url| safe_link(&url)) {
        return Some(h.walk_children_content(node, e.context).into());
    }
    rich(h, e)
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() < 1000
        && id
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '.' | '_' | ':' | '-'))
}
fn rich(h: &dyn Handlers, e: &Element) -> Option<HandlerResult> {
    let node = e.node;
    let has_class = |c| {
        node.attr("class")
            .is_some_and(|s| s.split_whitespace().any(|x| x == c))
    };
    let display = has_class("katex-display")
        || has_class("math-display")
        || has_class("display")
        || node.attr("display").as_deref() == Some("block");
    let literal = |node: &htmd::node::Node<'_>| {
        h.walk_children_content(
            node,
            htmd::element_handler::Context {
                literal: true,
                ..htmd::element_handler::Context::INLINE
            },
        )
    };
    let math = |tex: &str, display| {
        let t = media::valid_markup(media::math_markup(tex, display))?;
        Some(if display { format!("\n\n{t}\n\n") } else { t }.into())
    };
    match e.tag {
        "nav" if node.attr("data-rabbit-volume").as_deref() == Some("1") => None,
        "nav"
            if node.attr("data-rabbit-toc").as_deref() == Some("1")
                || node.attr("role").as_deref() == Some("doc-toc")
                    && node
                        .find(|n| {
                            n.tag_name() == Some("a")
                                && n.attr("href").is_some_and(|url| url.starts_with('#'))
                        })
                        .is_some() =>
        {
            Some(format!("\n\n{}\n\n", syntax::TOC).into())
        }
        "section" | "div"
            if has_class("footnotes")
                || node.attr("data-footnotes").is_some()
                || node.attr("role").as_deref() == Some("doc-endnotes") =>
        {
            blocks::definitions(h, e).or_else(|| h.fallback(e))
        }
        "figcaption"
            if node.attr("aria-hidden").as_deref() == Some("true")
                && node
                    .parent()
                    .and_then(|p| p.find(|n| n.tag_name() == Some("img")))
                    .is_some_and(|n| {
                        n.attr("alt")
                            .is_some_and(|alt| alt.trim() == literal(node).trim())
                    }) =>
        {
            None
        }
        "a" if blocks::backlink(node) => None,
        "a" if blocks::reference(node) => blocks::note_link(node).or_else(|| h.fallback(e)),
        "sup"
            if node
                .find(|n| n.tag_name() == Some("a") && blocks::reference(n))
                .is_some() =>
        {
            Some(h.walk_children_content(node, e.context).into())
        }
        "hr" => Some("\n\n---\n\n".into()),
        "div"
            if has_class("page-break")
                || style(e, "page-break-after").as_deref() == Some("always")
                || style(e, "break-after").as_deref() == Some("page") =>
        {
            let body = h.walk_children_content(node, e.context);
            Some(
                format!(
                    "\n\n{}{}\n\n",
                    if body.trim().is_empty() {
                        String::new()
                    } else {
                        format!("{}\n\n", body.trim())
                    },
                    syntax::PAGE_BREAK
                )
                .into(),
            )
        }
        "p" if node
            .attr("class")
            .is_some_and(|s| s.starts_with("MsoHeading") || s == "MsoTitle") =>
        {
            let class = node.attr("class")?;
            let level = class
                .strip_prefix("MsoHeading")
                .and_then(|s| s.parse::<usize>().ok())
                .unwrap_or(1)
                .clamp(1, 6);
            let title = h.walk_children_content(node, htmd::element_handler::Context::INLINE);
            Some(format!("\n\n{} {}\n\n", "#".repeat(level), title.trim()).into())
        }
        // Google Docs wraps an entire fragment in a normal-weight <b>.
        "b" if style(e, "font-weight").is_some_and(|s| matches!(s.as_str(), "normal" | "400")) => {
            Some(h.walk_children_content(node, e.context).into())
        }
        "table" => tables::read(h, e),
        "h1" | "h2" | "h3" | "h4" | "h5" | "h6" if node.attr("id").is_some() => {
            let mut result = h.fallback(e)?;
            let id = node.attr("id")?;
            let title = literal(node);
            if valid_id(&id) && syntax::anchor_name(&title) != id.as_ref() {
                let pos = result.content.trim_end().len();
                result.content.insert_str(pos, &format!(" {{#{id}}}"));
            }
            Some(result)
        }
        "a" if node
            .attr("href")
            .is_some_and(|v| v.starts_with('#') && v.contains('%')) =>
        {
            let mut result = h.fallback(e)?;
            let url = node.attr("href")?;
            let id = syntax::decode_fragment(&url[1..]);
            if valid_id(&id) {
                result.content = result
                    .content
                    .replace(&format!("]({url})"), &format!("](#{id})"));
            }
            Some(result)
        }
        "sup" if has_class("footnote-definition-label") => None,
        "sup" if has_class("footnote-reference") => {
            if let Some(anchor) = node.find(|n| n.tag_name() == Some("a"))
                && let Some(url) = anchor.attr("href")
                && let Some(target) = url.strip_prefix('#')
                && let id = syntax::decode_fragment(target)
                && valid_id(&id)
            {
                Some(format!("[^{id}]").into())
            } else {
                h.fallback(e)
            }
        }
        "div"
            if has_class("footnote-definition")
                && node.attr("id").is_some_and(|s| valid_id(&s)) =>
        {
            let key = node.attr("id")?;
            let note = h.walk_children_content(node, e.context);
            let text = note.trim().replace('\n', "\n    ");
            Some(format!("\n\n[^{key}]: {text}\n\n").into())
        }
        "input" if node.attr("type")?.eq_ignore_ascii_case("checkbox") => Some(
            if node.attr("checked").is_some() {
                "☑ "
            } else {
                "☐ "
            }
            .into(),
        ),
        "input" => None,
        "mark" | "sup" | "sub" | "del" | "s" | "strike" => {
            if e.tag == "sup"
                && (has_class("footnote-reference")
                    || node.find(|n| n.tag_name() == Some("a")).is_some())
            {
                return h.fallback(e);
            }
            let s = h.walk_children_content(node, htmd::element_handler::Context::INLINE);
            let mark = match e.tag {
                "mark" => "==",
                "sup" => "^",
                "sub" => "~",
                _ => "~~",
            };
            Some(format!("{mark}{s}{mark}").into())
        }
        "img" if node.attr("data-rabbit-math").is_some() => {
            math(&node.attr("alt")?, display).or_else(|| h.fallback(e))
        }
        "script" => {
            let ty = node.attr("type")?.to_ascii_lowercase();
            if ty.split(';').next()?.trim() != "math/tex" {
                return None;
            }
            math(&node.first_child()?.text()?, ty.contains("display"))
        }
        "math" | "span" | "div"
            if e.tag == "math" || has_class("katex") || has_class("katex-display") =>
        {
            let tex = node.attr("alttext").map(|s| s.to_string()).or_else(|| {
                let annotation = node.find(|n| {
                    n.tag_name() == Some("annotation")
                        && n.attr("encoding")
                            .is_some_and(|s| s.eq_ignore_ascii_case("application/x-tex"))
                })?;
                Some(annotation.first_child()?.text()?.to_string())
            });
            tex.or_else(|| {
                let root = node.find(|n| n.tag_name() == Some("math"))?;
                mathml::read(&root)
            })
            .and_then(|tex| math(&tex, display))
            .or_else(|| h.fallback(e))
        }
        "pre" | "div" if has_class("mermaid") => {
            let markup = media::diagram_markup(literal(node).trim());
            media::valid_markup(markup)
                .map(|m| format!("\n\n{m}\n\n").into())
                .or_else(|| h.fallback(e))
        }
        "pre" => blocks::pre(e).or_else(|| h.fallback(e)),
        "span" | "u" if node.attr("style").is_some() || e.tag == "u" => {
            let mut open = String::new();
            let mut close = String::new();
            let mut wrap = |a: &str, b: &str| {
                open.push_str(a);
                close.insert_str(0, b);
            };
            let deco = style(e, "text-decoration-line")
                .or_else(|| style(e, "text-decoration"))
                .unwrap_or_default();
            if e.tag == "u" || deco.contains("underline") {
                wrap("<u>", "</u>");
            }
            if deco.contains("line-through") {
                wrap("~~", "~~");
            }
            if style(e, "font-weight").is_some_and(|s| {
                matches!(
                    s.as_str(),
                    "bold" | "bolder" | "600" | "700" | "800" | "900"
                )
            }) {
                wrap("**", "**");
            }
            if style(e, "font-style").is_some_and(|s| s == "italic" || s == "oblique") {
                wrap("*", "*");
            }
            match style(e, "vertical-align").as_deref() {
                Some("super") => wrap("^", "^"),
                Some("sub") => wrap("~", "~"),
                _ => {}
            }
            if open.is_empty() {
                return h.fallback(e);
            }
            let text = h.walk_children_content(node, htmd::element_handler::Context::INLINE);
            if text.trim().is_empty() || text.contains('\n') {
                return Some(text.into());
            }
            let start = text.len() - text.trim_start().len();
            let end = text.trim_end().len();
            Some(
                format!(
                    "{}{open}{}{close}{}",
                    &text[..start],
                    text.trim(),
                    &text[end..]
                )
                .into(),
            )
        }
        _ => h.fallback(e),
    }
}

fn style(e: &Element, property: &str) -> Option<String> {
    e.node.attr("style")?.split(';').rev().find_map(|s| {
        let (k, v) = s.split_once(':')?;
        k.trim().eq_ignore_ascii_case(property).then(|| {
            v.split('!')
                .next()
                .unwrap_or("")
                .trim()
                .to_ascii_lowercase()
        })
    })
}

pub(super) fn options() -> pulldown_cmark::Options {
    use pulldown_cmark::Options;
    Options::ENABLE_TABLES
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_HEADING_ATTRIBUTES
        | Options::ENABLE_MATH
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
}

pub(super) fn render(
    s: &str,
    base: Resolver<'_>,
    notes: &mut Vec<String>,
    clipboard: bool,
    page: Option<super::volumes::Page<'_>>,
) -> String {
    use pulldown_cmark::{CodeBlockKind, Event, Parser, Tag, TagEnd, html::push_html};
    let options = options();
    let mut events = vec![];
    let mut media_block = None;
    let mut heading = None;
    let mut anchors = syntax::Anchors::default();
    let mut slots = Vec::new();
    let mut contents = s.contains(syntax::TOC_BLOCK).then(|| {
        String::from("<nav role=\"doc-toc\" data-rabbit-toc=\"1\" aria-label=\"目录\"><strong>目录</strong><ol>\n")
    });
    let mut title = String::new();
    for e in Parser::new_ext(s, options) {
        if let Some((_, ref mut text)) = heading {
            let text: &mut String = text;
            if let Event::Text(t) | Event::Code(t) | Event::DisplayMath(t) | Event::InlineMath(t) =
                &e
            {
                text.push_str(t);
            }
        }
        match e {
            Event::Start(Tag::Heading { level, id, .. }) => {
                heading = Some((events.len(), String::new()));
                events.push(Event::Start(Tag::Heading {
                    level,
                    id,
                    classes: vec![],
                    attrs: vec![],
                }));
            }
            Event::End(TagEnd::Heading(_)) => {
                if let Some((i, text)) = heading.take()
                    && let Event::Start(Tag::Heading { id, level, .. }) = &mut events[i]
                {
                    let anchor = anchors.unique(&text, id.as_deref());
                    if let Some(body) = &mut contents && !text.trim().is_empty() {
                        use std::fmt::Write as _;
                        let _ = writeln!(body, r##"<li style="--level:{}"><a href="#{}">{}</a></li>"##,
                            *level as usize - 1, escape(&anchor), escape(&text));
                    }
                    *id = Some(anchor.into());
                    if title.is_empty() {
                        title = text;
                    }
                }
                events.push(e);
            }
            Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(ref lang))) => {
                let info = format!("~~~{lang}");
                let tag = syntax::code::header(&info).map_or("", |r| &info[r]);
                if syntax::code::valid_tag(tag) && !tag.is_empty() {
                    media_block = Some((tag.to_owned(), String::new()));
                } else {
                    events.push(e);
                }
            }
            Event::Text(t) if media_block.is_some() => media_block.as_mut().unwrap().1.push_str(&t),
            Event::End(TagEnd::CodeBlock) if media_block.is_some() => {
                let (lang, src) = media_block.take().unwrap();
                if ["math","tex","latex","katex"].iter().any(|v| lang.eq_ignore_ascii_case(v)) {
                    events.push(formula(src.trim_end(), true, notes, clipboard));
                    continue;
                }
                if !lang.eq_ignore_ascii_case("mermaid") {
                    events.push(Event::Html(highlighted_block(&src,&lang).into()));
                    continue;
                }
                match media::diagram(&src, false)
                    .and_then(|a| Ok((a.editable_uri(&media::diagram_markup(&src))?, a.size[0])))
                {
                    Ok((uri, width)) => events.push(Event::Html(
                        format!(
                            r#"<figure><img alt="Mermaid" width="{width:.0}" src="{uri}"></figure>"#
                        )
                        .into(),
                    )),
                    Err(e) => {
                        notes.push(e.to_string());
                        events.push(Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(
                            lang.into(),
                        ))));
                        events.push(Event::Text(src.into()));
                        events.push(Event::End(TagEnd::CodeBlock));
                    }
                }
            }
            Event::DisplayMath(ref tex) | Event::InlineMath(ref tex) => {
                events.push(formula(
                    tex,
                    matches!(e, Event::DisplayMath(_)),
                    notes,
                    clipboard,
                ));
            }
            Event::InlineHtml(ref t)
                if matches!(
                    t.as_ref(),
                    "<mark>"
                        | "</mark>"
                        | "<sup>"
                        | "</sup>"
                        | "<sub>"
                        | "</sub>"
                        | "<br>"
                        | "<br />"
                        | "<br/>"
                        | "<kbd>"
                        | "</kbd>"
                        | "<u>"
                        | "</u>"
                ) =>
            {
                events.push(e)
            }
            Event::Html(t) if t.trim() == syntax::TOC_BLOCK => {
                slots.push(events.len());
                events.push(Event::Html("".into()));
            }
            Event::Html(t) if syntax::page_break(&t)=>events.push(Event::Html("<div class=\"page-break\" style=\"break-after:page;page-break-after:always\"></div>\n".into())),
            Event::Html(t) | Event::InlineHtml(t) => events.push(Event::Text(t)),
            Event::Start(Tag::Image {
                link_type,
                dest_url,
                title,
                id,
            }) => {
                let src = media::picture(&dest_url, base)
                    .and_then(|a| a.data_uri())
                    .unwrap_or_else(|e| {
                        notes.push(e.to_string());
                        String::new()
                    });
                events.push(Event::Start(Tag::Image {
                    link_type,
                    dest_url: src.into(),
                    title,
                    id,
                }));
            }
            Event::Start(Tag::Link {
                link_type,
                dest_url,
                title,
                id,
            }) => {
                let dest_url = if !safe_link(&dest_url) {
                    "#".into()
                } else if let Some(url)=page.and_then(|p|p.resolve(&dest_url)) {
                    url.into()
                } else {
                    dest_url
                };
                events.push(Event::Start(Tag::Link { link_type, dest_url, title, id }));
            }
            _ => events.push(e),
        }
    }
    if let Some(mut body) = contents {
        body.push_str("</ol></nav>\n");
        let mut remaining = 64usize * 1024 * 1024;
        for slot in slots {
            if let Some(next) = remaining.checked_sub(body.len()) {
                events[slot] = Event::Html(body.clone().into());
                remaining = next;
            } else {
                events[slot] = Event::Text(syntax::TOC.into());
                if remaining > 0 {
                    notes.push("重复目录过大，后续目录已保留为标记。".into());
                }
                remaining = 0;
            }
        }
    }
    if clipboard {
        let mut body = String::new();
        push_html(&mut body, events.into_iter());
        return body;
    }
    if title.is_empty() {
        title = "Rabbit".into();
    }
    let mut out = format!(
        r#"<!doctype html>
<html lang="zh-CN"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<meta name="referrer" content="no-referrer">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; img-src data:; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'">
<title>{}</title><style>{}</style></head><body>
"#,
        escape(&title),
        include_str!("../../assets/export.css")
    );
    if let Some(p) = page {
        p.navigation(&mut out);
    }
    push_html(&mut out, events.into_iter());
    if let Some(p) = page {
        p.navigation(&mut out);
    }
    out.push_str("</body></html>\n");
    out
}

// SVG paths keep formulae sharp when a standalone page is zoomed or printed.
// Both image and accessible alternative travel with the file.
fn formula(
    tex: &str,
    display: bool,
    notes: &mut Vec<String>,
    clipboard: bool,
) -> pulldown_cmark::Event<'static> {
    use base64::{Engine, engine::general_purpose::STANDARD};
    use pulldown_cmark::Event;
    let rendered = if clipboard {
        media::formula(tex, display, false)
            .and_then(|a| Ok((a.data_uri()?, a.size[0], a.size[1] - a.baseline)))
    } else {
        media::math_svg(tex, display, false).and_then(|(svg, baseline)| {
            let tree = media::vector(&svg)?;
            let size = tree.size();
            Ok((
                format!("data:image/svg+xml;base64,{}", STANDARD.encode(svg)),
                size.width(),
                size.height() - baseline,
            ))
        })
    };
    match rendered {
        Ok((uri, w, descent)) => {
            let class = if display { "display" } else { "formula" };
            let alignment = if display {
                String::new()
            } else {
                format!(r#" style="vertical-align:-{:.2}px""#, descent.max(0.))
            };
            Event::InlineHtml(format!(r#"<img class="{class}" data-rabbit-math="1" alt="{}" width="{w:.2}"{alignment} src="{uri}">"#,escape(tex)).into())
        }
        Err(e) => {
            notes.push(e.to_string());
            Event::Code(media::math_markup(tex, display).into())
        }
    }
}
fn highlighted_block(text: &str, tag: &str) -> String {
    use std::fmt::Write as _;
    let rows = syntax::code::runs(tag, text);
    let mut out = format!(r#"<pre><code class="language-{}">"#, escape(tag));
    for (i, line) in text.split('\n').enumerate() {
        if i != 0 {
            out.push('\n');
        }
        if let Some(row) = rows.get(i) {
            let mut start = 0;
            for &(end, color) in row {
                let part = escape(&line[start..end]);
                if color == syntax::code::Tone::Plain.ink(false) {
                    out.push_str(&part);
                } else {
                    let _ = write!(out, r#"<span style="color:#{color:06x}">{part}</span>"#);
                }
                start = end;
            }
        } else {
            out.push_str(&escape(line));
        }
    }
    out.push_str("</code></pre>\n");
    out
}
pub(super) fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}
