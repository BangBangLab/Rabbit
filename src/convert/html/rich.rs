//! Reconstruct block and inline semantics from HTML and pasted fragments.
use super::{blocks, mathml, tables, valid_id};
use crate::{convert::safe_link, media, syntax};
use htmd::element_handler::{Element, HandlerResult, Handlers};

// Clipboard fragments have no trusted base URL. Never turn an external
// application's local image paths into references below the current note.
pub(super) fn pasted(h: &dyn Handlers, e: &Element) -> Option<HandlerResult> {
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

fn literal(h: &dyn Handlers, node: &htmd::node::Node<'_>) -> String {
    h.walk_children_content(
        node,
        htmd::element_handler::Context {
            literal: true,
            ..htmd::element_handler::Context::INLINE
        },
    )
}

pub(super) fn rich(h: &dyn Handlers, e: &Element) -> Option<HandlerResult> {
    let node = e.node;
    let has_class = |name| blocks::has_class(node, name);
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
                            .is_some_and(|alt| alt.trim() == literal(h, node).trim())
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
            let title = literal(h, node);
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
        _ => inline(h, e),
    }
}

fn inline(h: &dyn Handlers, e: &Element) -> Option<HandlerResult> {
    let node = e.node;
    let has_class = |name| blocks::has_class(node, name);
    let display = has_class("katex-display")
        || has_class("math-display")
        || has_class("display")
        || node.attr("display").as_deref() == Some("block");
    let math = |tex: &str, display| {
        let t = media::valid_markup(media::math_markup(tex, display))?;
        Some(if display { format!("\n\n{t}\n\n") } else { t }.into())
    };
    match e.tag {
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
            let markup = media::diagram_markup(literal(h, node).trim());
            media::valid_markup(markup)
                .map(|m| format!("\n\n{m}\n\n").into())
                .or_else(|| h.fallback(e))
        }
        "pre" => blocks::pre(e).or_else(|| h.fallback(e)),
        "span" | "u" if node.attr("style").is_some() || e.tag == "u" => styled(h, e),
        _ => h.fallback(e),
    }
}

fn styled(h: &dyn Handlers, e: &Element) -> Option<HandlerResult> {
    let node = e.node;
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
