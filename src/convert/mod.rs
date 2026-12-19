//! Import and export with native Rust codecs. All conversion takes place on
//! snapshots, so it cannot race with typing or overwrite a source document.
mod archive;
pub mod clipboard;
mod data;
mod fax;
mod html;
pub mod job;
mod latex;
mod package;
pub mod pdf;
mod pool;
mod read_pdf;
mod scans;
pub mod volumes;
mod word;
use crate::{assets, media, storage, syntax};
use anyhow::{Result, bail, ensure};
use md2star_rs::ast::{Attr, Block, Image, Inline};
use std::path::Path;

fn table_delimiter(align: md2star_rs::ast::Align) -> &'static str {
    use md2star_rs::ast::Align;
    match align {
        Align::Default => "---",
        Align::Left => ":---",
        Align::Center => ":---:",
        Align::Right => "---:",
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Markdown,
    Word,
    Pdf,
    Latex,
    Html,
}
impl Format {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Markdown => "md",
            Self::Word => "docx",
            Self::Pdf => "pdf",
            Self::Latex => "tex",
            Self::Html => "html",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Markdown => "Markdown",
            Self::Word => "Word",
            Self::Pdf => "PDF",
            Self::Latex => "LaTeX",
            Self::Html => "HTML",
        }
    }
    pub fn from_path(path: &Path) -> Result<Self> {
        Ok(match ext(path).as_str() {
            "docx" => Self::Word,
            "pdf" => Self::Pdf,
            "tex" | "latex" => Self::Latex,
            "html" | "htm" => Self::Html,
            "md" | "markdown" | "mdown" | "txt" | "mkd" => Self::Markdown,
            _ => bail!("请选择 .md、.docx、.pdf、.tex 或 .html 格式。"),
        })
    }
}
pub fn ext(path: &Path) -> String {
    path.extension()
        .unwrap_or_default()
        .to_string_lossy()
        .to_ascii_lowercase()
}
pub const TEXT_INPUTS: &[&str] = &["md", "markdown", "mdown", "mkd", "txt"];
pub const DOCUMENT_INPUTS: &[&str] = &[
    "pdf", "docx", "doc", "docm", "odt", "tex", "latex", "html", "htm", "epub",
];
pub const SHEET_INPUTS: &[&str] = &["csv", "tsv", "xlsx", "xlsm", "xlsb", "xls", "ods"];
pub const PRESENTATION_INPUTS: &[&str] = &["pptx", "pptm", "odp"];
pub const OCR_INPUTS: &[&str] = &["png", "jpg", "jpeg", "bmp", "webp", "tif", "tiff"];
const IMPORT_GROUPS: &[&[&str]] = &[
    DOCUMENT_INPUTS,
    SHEET_INPUTS,
    PRESENTATION_INPUTS,
    OCR_INPUTS,
];

pub fn all_inputs() -> Vec<&'static str> {
    TEXT_INPUTS
        .iter()
        .copied()
        .chain(IMPORT_GROUPS.iter().flat_map(|g| g.iter().copied()))
        .collect()
}
pub fn needs_import(path: &Path) -> bool {
    let extension = ext(path);
    IMPORT_GROUPS
        .iter()
        .any(|group| group.contains(&extension.as_str()))
}
pub struct Imported {
    pub text: String,
    pub notes: Vec<String>,
    pub resources: Option<assets::Scratch>,
}
impl Imported {
    pub fn base<'a>(&'a self, source: &'a Path) -> &'a Path {
        self.resources
            .as_ref()
            .map_or_else(|| storage::parent(source), |dir| dir.path())
    }
}
fn word_cleanup(s: &str) -> String {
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
fn code_block(text: &str, lang: &str) -> String {
    let longest = text
        .lines()
        .map(|line| line.trim_start().bytes().take_while(|&b| b == 96).count())
        .max()
        .unwrap_or(0);
    let fence = "`".repeat((longest + 1).max(3));
    format!("{fence}{lang}\n{text}\n{fence}")
}
pub fn import(path: &Path) -> Result<Imported> {
    ensure!(
        path.metadata()?.len() <= 256 * 1024 * 1024,
        "转换文件超过 256 MiB，请分段处理。"
    );
    let data = std::fs::read(path)?;
    let extension = ext(path);
    if matches!(extension.as_str(), "tif" | "tiff") {
        return scans::read(&data);
    }
    if matches!(extension.as_str(), "epub" | "odt" | "odp" | "pptx" | "pptm") {
        return package::read(&data, &extension);
    }
    let mut notes = Vec::new();
    let text = match extension.as_str() {
        "doc" | "docx" | "docm" => word::read(&data)?,
        "pdf" => return pdf::PdfSource::open_bytes(data)?.import(path, &Default::default()),
        "png" | "jpg" | "jpeg" | "bmp" | "webp" => read_pdf::ocr::image(&data, &mut notes)?,
        "tex" | "latex" => {
            notes.push("已转换常用 LaTeX 结构，未识别的命令保留原文。".into());
            latex::read(&storage::decode(&data)?.0)?
        }
        "htm" | "html" => html::read(&data)?,
        "csv" | "tsv" => data::delimited(&data, extension == "tsv")?,
        "xlsx" | "xlsm" | "xlsb" | "xls" | "ods" => data::workbook(&data, &mut notes)?,
        _ => storage::decode(&data)?.0,
    };
    finish_import(path, text, notes)
}
fn finish_import(path: &Path, mut text: String, mut notes: Vec<String>) -> Result<Imported> {
    let extension = ext(path);
    ensure!(!text.trim().is_empty(), "没有提取到可编辑的文本。");
    if matches!(
        extension.as_str(),
        "html" | "htm" | "docx" | "docm" | "tex" | "latex" | "pdf"
    ) {
        normalize_headings(&mut text);
    }
    let resources = if needs_import(path) && !SHEET_INPUTS.contains(&extension.as_str()) {
        assets::extract(&mut text, storage::parent(path), &mut notes)?
    } else {
        None
    };
    if extension == "pdf" && resources.is_some() && text.contains("![核对扫描原图（第 ") {
        text = text.replace("![核对扫描原图（第 ", "[核对扫描原图（第 ");
    }
    Ok(Imported {
        text,
        notes,
        resources,
    })
}

/// Do not turn a generated duplicate-heading suffix into a permanent
/// Markdown attribute. A partial PDF import may still need that suffix.
fn normalize_headings(text: &mut String) {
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
/// Canonicalize the alternative LaTeX delimiters outside code. pulldown-cmark
/// then understands them in the same way as dollar-delimited math.
pub fn normalize(markdown: &str) -> String {
    normalize_for(markdown, false)
}
fn normalize_for(markdown: &str, html: bool) -> String {
    let mut out = String::with_capacity(markdown.len());
    let mut fenced = None;
    let mut lines = markdown.lines();
    while let Some(line) = lines.next() {
        let s = line.trim();
        if let Some((ch, n)) = fenced {
            if s.bytes().take_while(|&c| c == ch).count() >= n && s.bytes().all(|c| c == ch) {
                fenced = None;
            }
            out.push_str(line);
        } else if s.starts_with("```") || s.starts_with("~~~") {
            let ch = s.as_bytes()[0];
            fenced = Some((ch, s.bytes().take_while(|&c| c == ch).count()));
            out.push_str(line);
        } else if syntax::contents(line) {
            out.push_str(syntax::TOC_BLOCK);
        } else if s.starts_with(['$', '\\'])
            && syntax::display::continuation(line, &mut lines, &mut out)
        {
            continue;
        } else if line.contains(['\\', '=', '$']) || (html && line.contains(['^', '~'])) {
            let mut last = 0;
            let marks = if line.contains("==") || (html && line.contains(['^', '~'])) {
                syntax::inline(line)
            } else {
                syntax::math_marks(line)
            };
            let mut changes = vec![];
            for m in marks {
                let (open, close) = match m.style {
                    syntax::Style::Highlight => ("<mark>", "</mark>"),
                    syntax::Style::Superscript if html => ("<sup>", "</sup>"),
                    syntax::Style::Subscript if html => ("<sub>", "</sub>"),
                    syntax::Style::Math { display } => {
                        // A display environment surrounded by prose separates
                        // punctuation onto its own line in Word and LaTeX.
                        let standalone = display
                            && line[..m.whole.start].trim().is_empty()
                            && line[m.whole.end..].trim().is_empty();
                        let delim = if standalone { "$$" } else { "$" };
                        let tex = &line[m.inner.clone()];
                        if line[m.whole.start..m.inner.start] == *delim && tex.trim() == tex {
                            continue;
                        }
                        changes.push((
                            m.whole.start..m.inner.start + tex.len() - tex.trim_start().len(),
                            delim,
                        ));
                        changes.push((m.inner.start + tex.trim_end().len()..m.whole.end, delim));
                        continue;
                    }
                    _ => continue,
                };
                changes.push((m.whole.start..m.inner.start, open));
                changes.push((m.inner.end..m.whole.end, close));
            }
            changes.sort_unstable_by_key(|(r, _)| r.start);
            for (range, t) in changes {
                if range.start >= last {
                    out.push_str(&line[last..range.start]);
                    out.push_str(t);
                    last = range.end;
                }
            }
            out.push_str(&line[last..]);
        } else {
            out.push_str(line);
        }
        out.push('\n');
    }
    out
}

pub const LAYOUT_LIMIT: usize = 96 * 1024 * 1024;

pub fn export_buffer<'a>(
    buf: &crate::buffer::Buffer,
    base: impl Into<assets::Resolver<'a>>,
    target: &Path,
    format: Format,
    expected: Option<storage::Stamp>,
) -> Result<Vec<String>> {
    let base = base.into();
    ensure!(
        format == Format::from_path(target)?,
        "目标扩展名和导出格式不一致。"
    );
    ensure!(buf.writable(), "原文件读取异常，无法安全导出。");
    if format == Format::Markdown {
        base.copy_to(storage::parent(target), buf)?;
        storage::save(target, buf, storage::Encoding::Utf8, expected)?;
        return Ok(vec![]);
    }
    ensure!(
        buf.len() <= LAYOUT_LIMIT,
        "排版导出限 96 MiB。请选中需要导出的片段或分章导出。"
    );
    export_with_stamp(&buf.full_text()?, base, target, format, expected)
}

pub fn export(markdown: &str, base: &Path, target: &Path, format: Format) -> Result<Vec<String>> {
    export_with_stamp(markdown, base, target, format, storage::Stamp::read(target))
}
pub fn export_with_stamp<'a>(
    markdown: &str,
    base: impl Into<assets::Resolver<'a>>,
    target: &Path,
    format: Format,
    expected: Option<storage::Stamp>,
) -> Result<Vec<String>> {
    let base = base.into();
    let mut notes = vec![];
    ensure!(
        format == Format::from_path(target)?,
        "目标扩展名和导出格式不一致。"
    );
    if format == Format::Markdown {
        if markdown.contains("rabbit-assets/") {
            base.copy_to(
                storage::parent(target),
                &crate::buffer::Buffer::new(markdown),
            )?;
        }
        storage::atomic_write(target, expected, |w| {
            w.write_all(markdown.as_bytes())?;
            Ok(())
        })?;
        return Ok(notes);
    }
    ensure!(
        markdown.len() <= LAYOUT_LIMIT,
        "排版导出限 96 MiB。请另存为 Markdown 或分章导出。"
    );
    let normalized = normalize_for(markdown, format == Format::Html);
    if format == Format::Html {
        let output = html::render(&normalized, base, &mut notes, false, None);
        storage::atomic_write(target, expected, |w| {
            w.write_all(output.as_bytes())?;
            Ok(())
        })?;
        return Ok(notes);
    }
    let mut doc = md2star_rs::reader::checked_read(&normalized).map_err(anyhow::Error::msg)?;
    // A Markdown file cannot opt into reading arbitrary local bibliography files.
    doc.meta.bibliography.clear();
    doc.meta.csl = None;
    prepare_contents(&mut doc, &mut notes);
    let bytes = match format {
        Format::Word => {
            use md2star_rs::ast::MetaValue;
            for (key, value) in [("toc-title", "目录"), ("toc-depth", "6")] {
                doc.meta
                    .raw
                    .entry(key.into())
                    .or_insert_with(|| MetaValue::String(value.into()));
            }
            // md2star otherwise moves the first H1 to the top as a Title.
            // This internal class opts out of promotion, retaining the native
            // Heading1 style and the source document's order and hierarchy.
            for b in &mut doc.blocks {
                if let Block::Heading { level: 1, attr, .. } = b {
                    attr.classes.push("bibliography-heading".into());
                }
            }
            prepare(&mut doc.blocks, base, &mut notes);
            let mut options = md2star_rs::Options::default();
            options.offline = true;
            options.allow_remote_images = false;
            options.lang = Some("zh-CN".into());
            options.reference_doc = Some(word::template::reference()?);
            options.code_styles = Some(syntax::code::runs);
            let output = md2star_rs::render(&doc, md2star_rs::Format::Docx, &options)
                .map_err(|e| anyhow::anyhow!("Word 导出失败：{e}"))?;
            notes.extend(output.warnings.into_iter().map(|w| w.message));
            output.bytes
        }
        Format::Pdf => pdf::write(&doc, base, &mut notes, pdf::PdfSettings::default())?,
        Format::Latex => latex::write(&doc, base, target, &mut notes)?.into_bytes(),
        Format::Markdown | Format::Html => unreachable!(),
    };
    storage::atomic_write(target, expected, |w| {
        w.write_all(&bytes)?;
        Ok(())
    })?;
    Ok(notes)
}

// A long outline repeated at every line can otherwise make document
// conversion quadratic. Keep the first marker and bound repeated expansions.
fn prepare_contents(doc: &mut md2star_rs::ast::Document, notes: &mut Vec<String>) {
    if !doc
        .blocks
        .iter()
        .any(|b| matches!(b,Block::RawHtml(s) if s.trim() == syntax::TOC_BLOCK))
    {
        return;
    }
    let cost = doc
        .blocks
        .iter()
        .map(|block| match block {
            Block::Heading { content, .. } => 512 + 3 * md2star_rs::ast::plain_text(content).len(),
            _ => 0,
        })
        .sum::<usize>()
        .max(1024);
    let mut remaining = (64 * 1024 * 1024 / cost).max(1);
    let mut skipped = false;
    for block in &mut doc.blocks {
        if matches!(block,Block::RawHtml(s) if s.trim() == syntax::TOC_BLOCK) {
            if remaining > 0 {
                remaining -= 1;
            } else {
                skipped = true;
                *block = Block::Paragraph(vec![Inline::Text(syntax::TOC.into())]);
            }
        }
    }
    if skipped {
        notes.push("重复目录过大，后续目录已保留为标记。".into());
    }
}
fn inline_images(content: &mut [Inline], base: assets::Resolver<'_>, notes: &mut Vec<String>) {
    for el in content {
        match el {
            Inline::Image(i) => match media::picture(&i.src, base).and_then(|art| art.data_uri()) {
                Ok(data) => i.src = data,
                Err(e) => {
                    notes.push(e.to_string());
                    *el = Inline::Text(format!("[{}]", i.alt_text()));
                }
            },
            Inline::Link { text, url, .. } => {
                if let Some(fragment) = url.strip_prefix('#') {
                    *url = format!("#{}", syntax::decode_fragment(fragment));
                } else if !safe_link(url) {
                    url.clear();
                }
                inline_images(text, base, notes);
            }
            Inline::Emph(x)
            | Inline::Strong(x)
            | Inline::Strikeout(x)
            | Inline::InlineNote(x)
            | Inline::Superscript(x)
            | Inline::Subscript(x) => inline_images(x, base, notes),
            _ => {}
        }
    }
}
fn prepare(blocks: &mut [Block], base: assets::Resolver<'_>, notes: &mut Vec<String>) {
    for block in blocks {
        match block {
            Block::RawHtml(text) if syntax::page_break(text) => *text = syntax::PAGE_BREAK.into(),
            Block::Mermaid { code, .. } => match media::diagram(code, false)
                .and_then(|art| Ok((art.editable_uri(&media::diagram_markup(code))?, art.size)))
            {
                Ok((src, size)) => {
                    let width = size[0].min(600.).min(780. * size[0] / size[1]);
                    *block = Block::Figure(Image {
                        src,
                        alt: vec![],
                        title: None,
                        attr: Attr {
                            kv: vec![
                                ("width".into(), format!("{width:.2}px")),
                                ("fig-alt".into(), "Mermaid 图表".into()),
                            ],
                            ..Default::default()
                        },
                    })
                }
                Err(e) => notes.push(e.to_string()),
            },
            Block::CodeBlock {
                lang: Some(lang),
                code,
                ..
            } if matches!(lang.as_str(), "math" | "latex" | "tex" | "katex") => {
                *block = Block::Paragraph(vec![Inline::Math {
                    display: true,
                    tex: code.clone(),
                }]);
            }
            Block::Heading { content, .. } | Block::Paragraph(content) => {
                inline_images(content, base, notes)
            }
            Block::Figure(i) => match media::picture(&i.src, base).and_then(|art| art.data_uri()) {
                Ok(data) => i.src = data,
                Err(e) => {
                    notes.push(e.to_string());
                    *block = Block::Paragraph(vec![Inline::Text(format!("[{}]", i.alt_text()))]);
                }
            },
            Block::Div { content, .. }
            | Block::BlockQuote(content)
            | Block::Notes(content)
            | Block::FootnoteDef { content, .. } => prepare(content, base, notes),
            Block::List { items, .. } => {
                for item in items {
                    prepare(&mut item.content, base, notes);
                }
            }
            Block::Table {
                headers,
                rows,
                caption,
                ..
            } => {
                for cell in headers.iter_mut().chain(rows.iter_mut().flatten()) {
                    inline_images(cell, base, notes);
                }
                inline_images(caption, base, notes);
            }
            _ => {}
        }
    }
}
pub fn safe_link(s: &str) -> bool {
    if s.len() > 8192 || s.trim() != s || s.chars().any(char::is_control) {
        return false;
    }
    let url = s.to_ascii_lowercase();
    url.starts_with("https://")
        || url.starts_with("http://")
        || url.starts_with("mailto:")
        || url.starts_with('#')
}
