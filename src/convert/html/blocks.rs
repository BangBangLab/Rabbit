//! Import the semantics of highlighted snippets and references. A syntax
//! highlighter inserts markup and line links that do not belong in the code.
use super::valid_id;
use htmd::{
    element_handler::{Element, HandlerResult, Handlers},
    node::Node,
};
use std::fmt::Write as _;

pub(super) fn has_class(node: &Node<'_>, name: &str) -> bool {
    node.attr("class")
        .is_some_and(|s| s.split_whitespace().any(|part| part == name))
}

fn language(node: &Node<'_>) -> Option<String> {
    let valid = |name: &str| {
        !name.is_empty()
            && name.len() <= 48
            && name
                .chars()
                .all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '+' | '#' | '.'))
    };
    for key in ["data-language", "data-lang"] {
        if let Some(value) = node.attr(key)
            && valid(&value)
        {
            return Some(value.to_string());
        }
    }
    let class = node.attr("class")?;
    let mut highlighted = false;
    for name in class.split_whitespace() {
        for prefix in ["language-", "lang-", "highlight-source-"] {
            if let Some(id) = name.strip_prefix(prefix)
                && valid(id)
            {
                return Some(id.into());
            }
        }
        if matches!(name, "sourceCode" | "hljs" | "highlight") {
            highlighted = true;
        }
    }
    if highlighted {
        return class
            .split_whitespace()
            .find(|name| {
                valid(name)
                    && !matches!(
                        *name,
                        "sourceCode"
                            | "hljs"
                            | "highlight"
                            | "numberSource"
                            | "numberLines"
                            | "line-numbers"
                            | "code"
                    )
            })
            .map(String::from);
    }
    None
}

fn raw_code(node: &Node<'_>, text: &mut String, depth: usize) -> Option<()> {
    if depth >= 128 {
        return None;
    }
    for child in node.children().iter() {
        if let Some(t) = child.text() {
            text.push_str(&t);
            continue;
        }
        match child.tag_name() {
            Some("br") => text.push('\n'),
            Some("style" | "script" | "template" | "noscript" | "button") | None => (),
            _ if child.attr("hidden").is_some()
                || child.attr("aria-hidden").as_deref() == Some("true")
                || ["lineno", "linenos", "line-numbers-rows", "line-number"]
                    .iter()
                    .any(|name| has_class(&child, name)) => {}
            Some(tag) => {
                let line = matches!(tag, "div" | "li") || has_class(&child, "line");
                if line && !text.is_empty() && !text.ends_with('\n') {
                    text.push('\n');
                }
                raw_code(&child, text, depth + 1)?;
                if matches!(tag, "div" | "li") && !text.ends_with('\n') {
                    text.push('\n');
                }
            }
        }
    }
    Some(())
}

pub(super) fn pre(e: &Element) -> Option<HandlerResult> {
    if e.context.literal || !e.context.is_block() {
        return None;
    }
    let node = e.node;
    let children = node.children();
    let code = children.iter().find(|c| c.tag_name() == Some("code"));
    let lang = code
        .as_ref()
        .and_then(language)
        .or_else(|| language(node))
        .or_else(|| node.parent().as_ref().and_then(language))
        .unwrap_or_default();
    let mut text = String::new();
    raw_code(node, &mut text, 0)?;
    let text = text.strip_suffix('\n').unwrap_or(&text);
    Some(format!("\n\n{}\n\n", super::super::code_block(text, &lang)).into())
}

fn note_key(id: &str) -> Option<String> {
    let decoded = crate::syntax::decode_fragment(id);
    let mut key = decoded.as_ref();
    for prefix in ["user-content-fn-", "fn:", "fn-"] {
        if let Some(v) = key.strip_prefix(prefix) {
            key = v;
            break;
        }
    }
    if let Some(v) = key.strip_prefix("fn")
        && !v.is_empty()
        && v.bytes().all(|b| b.is_ascii_digit())
    {
        key = v;
    }
    valid_id(key).then(|| key.to_owned())
}
pub(super) fn note_link(node: &Node<'_>) -> Option<HandlerResult> {
    let id = node.attr("href")?;
    let key = note_key(id.strip_prefix('#')?)?;
    Some(format!("[^{key}]").into())
}

pub(super) fn reference(n: &Node<'_>) -> bool {
    has_class(n, "footnote-ref")
        || has_class(n, "footnoteRef")
        || has_class(n, "footnote-reference")
        || n.attr("data-footnote-ref").is_some()
        || n.attr("role").as_deref() == Some("doc-noteref")
}

pub(super) fn backlink(n: &Node<'_>) -> bool {
    has_class(n, "footnote-back")
        || has_class(n, "footnoteBack")
        || has_class(n, "footnote-backref")
        || n.attr("data-footnote-backref").is_some()
        || n.attr("role").as_deref() == Some("doc-backlink")
}

pub(super) fn definitions(h: &dyn Handlers, e: &Element) -> Option<HandlerResult> {
    // Pandoc, GitHub, Quarto and several publishing engines place the notes
    // in one section. Keep ordinary ordered lists inside a note as lists.
    let mut text = String::new();
    for node in e.node.children().iter() {
        match node.tag_name() {
            Some("ol") => {
                for li in node.children().iter() {
                    if li.tag_name() != Some("li") {
                        continue;
                    }
                    let key = note_key(&li.attr("id")?)?;
                    let body = h.walk_children_content(&li, e.context);
                    let body = body.trim().replace('\n', "\n    ");
                    write!(text, "\n\n[^{key}]: {body}").ok()?;
                }
            }
            Some("hr") => (),
            Some("h2") if has_class(&node, "sr-only") || has_class(&node, "visually-hidden") => (),
            Some(_) => return None,
            None if node.text().is_some_and(|t| !t.trim().is_empty()) => return None,
            _ => (),
        }
    }
    (!text.is_empty()).then(|| format!("{text}\n\n").into())
}
