//! Serialize normalized Markdown as a standalone document or clipboard fragment.
use crate::{
    assets::Resolver,
    convert::{safe_link, volumes::Page},
    media, syntax,
};
use pulldown_cmark::{CodeBlockKind, Event, Parser, Tag, TagEnd, html::push_html};

pub(in crate::convert) fn options() -> pulldown_cmark::Options {
    use pulldown_cmark::Options;
    Options::ENABLE_TABLES
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_HEADING_ATTRIBUTES
        | Options::ENABLE_MATH
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
}

fn emit_code(
    events: &mut Vec<Event<'_>>,
    lang: String,
    src: String,
    notes: &mut Vec<String>,
    clipboard: bool,
) {
    if ["math", "tex", "latex", "katex"]
        .iter()
        .any(|v| lang.eq_ignore_ascii_case(v))
    {
        events.push(formula(src.trim_end(), true, notes, clipboard));
        return;
    }
    if ["openui", "openui-lang", "oui"]
        .iter()
        .any(|v| lang.eq_ignore_ascii_case(v))
    {
        match media::openui(&src, false)
            .and_then(|a| Ok((a.editable_uri(&media::openui_markup(&src))?, a.size[0])))
        {
            Ok((uri, width)) => events.push(Event::Html(
                format!(r#"<figure><img alt="OpenUI" width="{width:.0}" src="{uri}"></figure>"#)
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
        return;
    }
    if !lang.eq_ignore_ascii_case("mermaid") {
        events.push(Event::Html(highlighted_block(&src, &lang).into()));
        return;
    }
    match media::diagram(&src, false)
        .and_then(|a| Ok((a.editable_uri(&media::diagram_markup(&src))?, a.size[0])))
    {
        Ok((uri, width)) => events.push(Event::Html(
            format!(r#"<figure><img alt="Mermaid" width="{width:.0}" src="{uri}"></figure>"#)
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

fn insert_contents(
    events: &mut [Event<'_>],
    slots: Vec<usize>,
    mut body: String,
    notes: &mut Vec<String>,
) {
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

fn wrap(
    events: Vec<Event<'_>>,
    mut title: String,
    clipboard: bool,
    page: Option<Page<'_>>,
) -> String {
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
        include_str!("../../../assets/export.css")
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

pub(in crate::convert) fn render(
    s: &str,
    base: Resolver<'_>,
    notes: &mut Vec<String>,
    clipboard: bool,
    page: Option<Page<'_>>,
) -> String {
    let options = options();
    let mut events = vec![];
    let mut media_block = None;
    let mut html_block: Option<String> = None;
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
                    if let Some(body) = &mut contents
                        && !text.trim().is_empty()
                    {
                        use std::fmt::Write as _;
                        let _ = writeln!(
                            body,
                            r##"<li style="--level:{}"><a href="#{}">{}</a></li>"##,
                            *level as usize - 1,
                            escape(&anchor),
                            escape(&text)
                        );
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
                emit_code(&mut events, lang, src, notes, clipboard);
            }
            Event::DisplayMath(ref tex) | Event::InlineMath(ref tex) => {
                events.push(formula(
                    tex,
                    matches!(e, Event::DisplayMath(_)),
                    notes,
                    clipboard,
                ));
            }
            Event::Start(Tag::HtmlBlock) => {
                html_block = Some(String::new());
            }
            Event::Html(t) if html_block.is_some() => {
                html_block.as_mut().unwrap().push_str(&t);
            }
            Event::End(TagEnd::HtmlBlock) if html_block.is_some() => {
                let raw = html_block.take().unwrap();
                if raw.trim() == syntax::TOC_BLOCK {
                    slots.push(events.len());
                    events.push(Event::Html("".into()));
                } else if syntax::page_break(&raw) {
                    let marker = "<div class=\"page-break\" style=\"break-after:page;page-break-after:always\"></div>\n";
                    events.push(Event::Html(marker.into()));
                } else if crate::html_table::is_table_html(&raw) {
                    match crate::html_table::parse(&raw) {
                        Ok(table) => {
                            let html = table.to_safe_html_with_math(|tex, display| {
                                formula_html(tex, display, notes, clipboard)
                            });
                            events.push(Event::Html(html.into()));
                        }
                        Err(e) => {
                            notes.push(e.to_string());
                            events.push(Event::Text(raw.into()));
                        }
                    }
                } else {
                    events.push(Event::Text(raw.into()));
                }
            }
            Event::InlineHtml(ref t) if allowed_inline(t) => events.push(e),
            Event::Html(t) if t.trim() == syntax::TOC_BLOCK => {
                slots.push(events.len());
                events.push(Event::Html("".into()));
            }
            Event::Html(t) if syntax::page_break(&t) => {
                let marker = "<div class=\"page-break\" style=\"break-after:page;page-break-after:always\"></div>\n";
                events.push(Event::Html(marker.into()));
            }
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
                } else if let Some(url) = page.and_then(|p| p.resolve(&dest_url)) {
                    url.into()
                } else {
                    dest_url
                };
                events.push(Event::Start(Tag::Link {
                    link_type,
                    dest_url,
                    title,
                    id,
                }));
            }
            _ => events.push(e),
        }
    }
    if let Some(body) = contents {
        insert_contents(&mut events, slots, body, notes);
    }
    wrap(events, title, clipboard, page)
}

fn allowed_inline(tag: &str) -> bool {
    matches!(
        tag,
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
    )
}

fn render_formula_img(
    tex: &str,
    display: bool,
    notes: &mut Vec<String>,
    clipboard: bool,
) -> Option<String> {
    use base64::{Engine, engine::general_purpose::STANDARD};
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
            Some(format!(
                r#"<img class="{class}" data-rabbit-math="1" alt="{}" width="{w:.2}"{alignment} src="{uri}">"#,
                escape(tex)
            ))
        }
        Err(e) => {
            notes.push(e.to_string());
            None
        }
    }
}

fn formula_html(tex: &str, display: bool, notes: &mut Vec<String>, clipboard: bool) -> String {
    render_formula_img(tex, display, notes, clipboard)
        .unwrap_or_else(|| format!("<code>{}</code>", escape(&media::math_markup(tex, display))))
}

// SVG paths keep formulae sharp when a standalone page is zoomed or printed.
// Both image and accessible alternative travel with the file.
fn formula(
    tex: &str,
    display: bool,
    notes: &mut Vec<String>,
    clipboard: bool,
) -> pulldown_cmark::Event<'static> {
    match render_formula_img(tex, display, notes, clipboard) {
        Some(img) => Event::InlineHtml(img.into()),
        None => Event::Code(media::math_markup(tex, display).into()),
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
pub(in crate::convert) fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}
