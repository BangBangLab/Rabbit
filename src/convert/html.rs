//! Decode HTML files and configure the shared clipboard and document parser.
use super::word_cleanup;
use crate::storage;
use anyhow::{Context, Result};
mod blocks;
mod mathml;
mod rich;
mod tables;
mod writer;
use rich::{pasted, rich};
pub(super) use writer::{escape, options, render};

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

/// Extract `(tex, display)` from a standalone HTML math element (such as `<math>...</math>`).
pub(crate) fn math_from_html(fragment: &str) -> Option<(String, bool)> {
    let md = parse(fragment, true).ok()?;
    let trimmed = md.trim();
    let marks = crate::syntax::math_marks(trimmed);
    let mark = marks.first()?;
    let tex = trimmed[mark.inner.clone()].trim();
    if tex.is_empty() {
        return None;
    }
    let display = matches!(mark.style, crate::syntax::Style::Math { display: true });
    Some((tex.to_owned(), display))
}

fn valid_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() < 1000
        && id
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '.' | '_' | ':' | '-'))
}
