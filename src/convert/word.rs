//! Recover formatting that is not exposed by docxleaf. Keep text from the
//! current Word document. A suggested TeX spelling is accepted only if it
//! reproduces the entire Office Math fragment byte for byte.
mod template;
mod writer;
use super::{
    archive::{Archive, xml},
    table_delimiter, word_cleanup,
};
use crate::{media, syntax};
use anyhow::Result;
use md2star_rs::ast::Align;
use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag};
use roxmltree::Node;
use std::{
    collections::{HashMap, HashSet},
    ops::Range,
};
pub(super) use writer::write;

const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";
const M: &str = "http://schemas.openxmlformats.org/officeDocument/2006/math";
const RB: &str = "urn:rabbit-markdown:word:1";
type Edit = (Range<usize>, String);

pub(super) fn read(bytes: &[u8]) -> Result<String> {
    let markdown = read_text(bytes)?;
    let mut text = word_cleanup(&markdown);
    if !bytes.starts_with(b"PK") {
        return Ok(text);
    }
    if let Ok(mut archive) = Archive::open(bytes) {
        let notes_part = text
            .contains("[^")
            .then(|| archive.text("word/footnotes.xml").ok())
            .flatten();
        let footnotes = notes_part.as_deref().and_then(|s| xml(s).ok());
        if let Ok(source) = archive.text("word/document.xml")
            && let Ok(doc) = xml(&source)
        {
            let mut edits = Vec::new();
            enrich(&doc, footnotes.as_ref(), &text, &mut edits);
            text = apply(text, edits);
        }
        if let Some(doc) = footnotes {
            text = notes(&doc, text);
        }
    }
    Ok(text)
}

/// Word represents a rule as a paragraph with a bottom border and no
/// glyphs. A text-only reader normally drops this paragraph. Give it a
/// temporary text run in a private, in-memory copy and restore just those
/// standalone paragraphs. Do the same for standalone manual page breaks.
/// Never infer a break from automatic pagination or a rendered-page hint.
fn read_text(bytes: &[u8]) -> Result<String> {
    let convert = |source: &[u8]| {
        docxleaf::to_markdown_with(source, &docxleaf::Options::default().embed_images(true))
            .map_err(|e| anyhow::anyhow!("Word 导入失败：{e}"))
    };
    if bytes.starts_with(b"PK")
        && let Ok(mut archive) = Archive::open(bytes)
        && let Ok(source) = archive.text("word/document.xml")
        && (source.contains("pBdr") || source.contains("w:type=\"page\"") || source.contains("TOC"))
        && let Ok(doc) = xml(&source)
        && let Ok(Some(adapted)) = separators(bytes, &doc)
        && let Ok(text) = convert(&adapted)
    {
        return Ok(text
            .lines()
            .map(|s| match s.trim() {
                RULE => "---",
                BREAK => syntax::PAGE_BREAK,
                CONTENTS => syntax::TOC,
                _ => s,
            })
            .collect::<Vec<_>>()
            .join("\n"));
    }
    convert(bytes)
}
const RULE: &str = "RabbitTmpRulec4d52102698e";
const BREAK: &str = "RabbitTmpBreak5018fba2a425";
const CONTENTS: &str = "RabbitTmpContents406213838";
fn separators(bytes: &[u8], doc: &roxmltree::Document<'_>) -> Result<Option<Vec<u8>>> {
    use std::io::{Cursor, Write};
    use zip::{ZipArchive, ZipWriter, write::SimpleFileOptions};
    let source = doc.input_text();
    if source.contains(RULE)
        || source.contains(BREAK)
        || source.contains(CONTENTS)
        || !source.contains("xmlns:w=")
    {
        return Ok(None);
    }
    let mut edits = vec![];
    let Some(body) = doc.descendants().find(|n| n.has_tag_name((W, "body"))) else {
        return Ok(None);
    };
    // Cached TOC entries repeat the titles. Replace only actual field
    // controls, preserving manually typed lists, tables and visible prose.
    for sdt in body.children().filter(|n| n.has_tag_name((W, "sdt"))) {
        if sdt.descendants().any(|n| {
            n.has_tag_name((W, "instrText"))
                && n.text().and_then(|s| s.split_whitespace().next()) == Some("TOC")
        }) {
            edits.push((
                sdt.range(),
                format!("<w:p><w:r><w:t>{CONTENTS}</w:t></w:r></w:p>"),
            ));
        }
    }
    for p in body.children().filter(|n| n.has_tag_name((W, "p"))) {
        if p.descendants().any(|n| {
            n.is_element()
                && matches!(
                    n.tag_name().name(),
                    "t" | "drawing"
                        | "pict"
                        | "object"
                        | "fldChar"
                        | "sdt"
                        | "instrText"
                        | "oMath"
                        | "delText"
                        | "sectPr"
                )
        }) {
            continue;
        }
        let token = if p
            .descendants()
            .any(|n| n.has_tag_name((W, "br")) && n.attribute((W, "type")) == Some("page"))
        {
            BREAK
        } else if p.descendants().any(|n| {
            n.has_tag_name((W, "bottom"))
                && n.parent()
                    .is_some_and(|parent| parent.has_tag_name((W, "pBdr")))
                && !matches!(n.attribute((W, "val")), None | Some("none" | "nil"))
        }) {
            RULE
        } else {
            continue;
        };
        edits.push((
            p.range(),
            format!("<w:p><w:r><w:t>{token}</w:t></w:r></w:p>"),
        ));
    }
    if edits.is_empty() {
        return Ok(None);
    }
    let content = apply(source.to_owned(), edits);
    let mut input = ZipArchive::new(Cursor::new(bytes))?;
    let mut out = ZipWriter::new(Cursor::new(Vec::new()));
    for i in 0..input.len() {
        let file = input.by_index_raw(i)?;
        if file.name() == "word/document.xml" {
            out.start_file("word/document.xml", SimpleFileOptions::default())?;
            out.write_all(content.as_bytes())?;
        } else {
            out.raw_copy_file(file)?;
        }
    }
    Ok(Some(out.finish()?.into_inner()))
}
fn apply(input: String, mut edits: Vec<Edit>) -> String {
    if edits.is_empty() {
        return input;
    }
    edits.sort_unstable_by_key(|(r, _)| (r.start, std::cmp::Reverse(r.end)));
    let mut out = String::with_capacity(input.len());
    let mut pos = 0;
    for (r, s) in edits {
        if r.start < pos || input.get(r.clone()).is_none() {
            continue;
        }
        out.push_str(&input[pos..r.start]);
        out.push_str(&s);
        pos = r.end;
    }
    out.push_str(&input[pos..]);
    out
}
fn verified_equation(n: Node<'_, '_>) -> Option<String> {
    let attr = n.attribute_node((RB, "tex"))?;
    let tex = attr.value();
    if tex.len() > 24 * 1024 {
        return None;
    }
    let display = n.has_tag_name((M, "oMathPara"));
    let current = n.document().input_text();
    let before = &current[n.range().start..attr.range().start];
    let after = &current[attr.range().end..n.range().end];
    let recreated = md2star_rs::docx::math::convert(tex, display);
    if !recreated.warnings.is_empty() {
        return None;
    }
    let fragment = recreated.xml.strip_prefix(before.trim_end())?;
    // Older exports wrote empty matrix cells as <m:e/>. Only accept that
    // exact spelling as an alternative to the preserved space.
    const BLANK: &str = r#"<m:e><m:r><m:t xml:space="preserve"> </m:t></m:r></m:e>"#;
    if fragment != after
        && (!after.contains("<m:e/>") || fragment.replace(BLANK, "<m:e/>") != after)
    {
        return None;
    }
    media::valid_markup(media::math_markup(tex, display))
}
fn code(p: Node<'_, '_>) -> Option<(String, String)> {
    let language = p.attribute((RB, "language"))?;
    if language.is_empty()
        || language.len() > 48
        || !language
            .chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '-' | '+' | '_' | '#' | '.'))
    {
        return None;
    }
    let mut text = String::new();
    for n in p.descendants().filter(|n| n.is_element()) {
        if n.tag_name().namespace() != Some(W) {
            continue;
        }
        match n.tag_name().name() {
            "t" => text.push_str(n.text().unwrap_or("")),
            "br" | "cr" => text.push('\n'),
            "tab" => text.push('\t'),
            _ => {}
        }
    }
    Some((text, language.into()))
}

fn enrich(
    doc: &roxmltree::Document<'_>,
    footnotes: Option<&roxmltree::Document<'_>>,
    text: &str,
    edits: &mut Vec<Edit>,
) {
    let mut tables = vec![];
    let mut formulas = vec![];
    let mut languages = HashMap::<String, std::collections::VecDeque<String>>::new();
    for n in doc
        .descendants()
        .chain(footnotes.into_iter().flat_map(|d| d.descendants()))
        .filter(|n| n.is_element())
    {
        match (n.tag_name().namespace(), n.tag_name().name()) {
            (Some(M), "oMathPara") => formulas.push(n),
            (Some(M), "oMath") if !n.parent().is_some_and(|p| p.has_tag_name((M, "oMathPara"))) => {
                formulas.push(n)
            }
            (Some(W), "p") => {
                if let Some((value, lang)) = code(n) {
                    languages.entry(value).or_default().push_back(lang)
                }
            }
            (Some(W), "tbl") => tables.push(n),
            _ => {}
        }
    }
    let mut ranges = vec![];
    if !languages.is_empty() || !tables.is_empty() {
        for (event, r) in Parser::new_ext(
            text,
            Options::ENABLE_TABLES | Options::ENABLE_FOOTNOTES | Options::ENABLE_MATH,
        )
        .into_offset_iter()
        {
            match event {
                Event::Start(Tag::Table(_)) => ranges.push(r),
                Event::Start(Tag::CodeBlock(CodeBlockKind::Fenced(info))) if info.is_empty() => {
                    if let Some((_, content)) = text[r.clone()].split_once('\n')
                        && let Some((body, _)) = content.trim_end().rsplit_once('\n')
                        && let Some(langs) = languages.get_mut(body)
                        && let Some(lang) = langs.pop_front()
                    {
                        let pos = r.start
                            + text[r.clone()]
                                .bytes()
                                .take_while(|&b| b == b'`' || b == b'~')
                                .count();
                        edits.push((pos..pos, lang));
                    }
                }
                _ => {}
            }
        }
    }
    if tables.len() == ranges.len() {
        for (table, r) in tables.into_iter().zip(ranges) {
            header(table, &text[r.clone()], r.start, edits);
        }
    }
    if !formulas.is_empty() && formulas.iter().any(|n| n.attribute((RB, "tex")).is_some()) {
        let marks = syntax::math_marks(text);
        if formulas.len() == marks.len() {
            for (node, m) in formulas.into_iter().zip(marks) {
                if matches!(m.style, syntax::Style::Math { display: true })
                    == node.has_tag_name((M, "oMathPara"))
                    && let Some(markup) = verified_equation(node)
                {
                    edits.push((m.whole, markup));
                }
            }
        }
    }
}
fn header(table: Node<'_, '_>, source: &str, start: usize, edits: &mut Vec<Edit>) {
    let Some((head, rest)) = source.split_once('\n') else {
        return;
    };
    let Some(separator) = rest.lines().next() else {
        return;
    };
    let header = syntax::cells(head);
    let mut rows = table.children().filter(|n| n.has_tag_name((W, "tr")));
    let Some(first) = rows.next() else { return };
    let cells = first
        .children()
        .filter(|n| n.has_tag_name((W, "tc")))
        .collect::<Vec<_>>();
    if header.len() != cells.len()
        || header.is_empty()
        || header.len() > 1024
        || syntax::cells(separator).len() != header.len()
    {
        return;
    }
    let mut align = vec![Align::Default; cells.len()];
    for row in std::iter::once(first).chain(rows).take(3) {
        for (a, cell) in align
            .iter_mut()
            .zip(row.children().filter(|n| n.has_tag_name((W, "tc"))))
        {
            if *a == Align::Default
                && let Some(jc) = cell.descendants().find(|n| n.has_tag_name((W, "jc")))
            {
                *a = match jc.attribute((W, "val")) {
                    Some("right" | "end") => Align::Right,
                    Some("left" | "start") => Align::Left,
                    Some("center") => Align::Center,
                    _ => Align::Default,
                }
            }
        }
    }
    let mut delimiters = String::from("|");
    for ((a, cell), r) in align.into_iter().zip(cells).zip(header) {
        delimiters.push(' ');
        delimiters.push_str(table_delimiter(a));
        delimiters.push_str(" |");
        let raw = &head[r.clone()];
        if raw.len() >= 4
            && raw.starts_with("**")
            && raw.ends_with("**")
            && cell
                .descendants()
                .any(|n| n.attribute((RB, "auto")) == Some("header"))
            && !cell
                .descendants()
                .any(|n| n.has_tag_name((W, "b")) && n.attribute((RB, "auto")).is_none())
        {
            edits.push((start + r.start..start + r.start + 2, String::new()));
            edits.push((start + r.end - 2..start + r.end, String::new()));
        }
    }
    let at = start + head.len() + 1;
    edits.push((at..at + separator.len(), delimiters));
}
fn notes(doc: &roxmltree::Document<'_>, text: String) -> String {
    let mut labels = HashMap::new();
    for n in doc
        .descendants()
        .filter(|n| n.has_tag_name((W, "footnote")))
    {
        if let (Some(id), Some(label)) = (n.attribute((W, "id")), n.attribute((RB, "label")))
            && !label.is_empty()
            && label.len() <= 999
            && !label.chars().any(char::is_control)
            && !label.contains(['[', ']'])
        {
            labels.insert(id.to_owned(), label.to_owned());
        }
    }
    if labels.is_empty() {
        return text;
    }
    let mut definitions = Vec::new();
    let mut links = Vec::new();
    let mut used = HashSet::new();
    for (event, r) in Parser::new_ext(
        &text,
        Options::ENABLE_TABLES | Options::ENABLE_FOOTNOTES | Options::ENABLE_MATH,
    )
    .into_offset_iter()
    {
        match event {
            Event::Start(Tag::FootnoteDefinition(label)) => {
                if !labels.contains_key(label.as_ref()) {
                    used.insert(label.to_lowercase());
                }
                definitions.push((label.to_string(), r))
            }
            Event::FootnoteReference(label) => links.push((label.to_string(), r)),
            _ => {}
        }
    }
    let mut edits = vec![];
    let mut earlier = HashMap::<_, String>::new();
    let mut names = HashMap::new();
    let mut next = HashMap::new();
    for (old, r) in definitions {
        let Some(name) = labels.get(&old) else {
            continue;
        };
        let original = &text[r.clone()];
        let Some((_, body)) = original.split_once("]:") else {
            continue;
        };
        let key = (name, body.trim());
        if let Some(previous) = earlier.get(&key) {
            names.insert(old, previous.clone());
            edits.push((r, String::new()));
            continue;
        }
        let mut selected = name.clone();
        let n = next.entry(name).or_insert(2);
        while !used.insert(selected.to_lowercase()) {
            selected = format!("{name}-{n}");
            *n += 1;
        }
        edits.push((r.start + 2..r.start + 2 + old.len(), selected.clone()));
        earlier.insert(key, selected.clone());
        names.insert(old, selected);
    }
    for (label, r) in links {
        if let Some(name) = names.get(&label) {
            edits.push((r, format!("[^{name}]")));
        }
    }
    apply(text, edits)
}
