//! Translate the common document tree into an offline Word document.
use super::template;
use crate::{assets, convert::safe_link, media, syntax};
use anyhow::Result;
use md2star_rs::ast::{Attr, Block, Document, Image, Inline, MetaValue};

pub(in crate::convert) fn write(
    mut doc: Document,
    base: assets::Resolver<'_>,
    notes: &mut Vec<String>,
) -> Result<Vec<u8>> {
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
    prepare(&mut doc.blocks, base, notes);
    let mut options = md2star_rs::Options::default();
    options.offline = true;
    options.allow_remote_images = false;
    options.lang = Some("zh-CN".into());
    options.reference_doc = Some(template::reference()?);
    options.code_styles = Some(syntax::code::runs);
    options.html_table = Some(word_span_table);
    let output = md2star_rs::render(&doc, md2star_rs::Format::Docx, &options)
        .map_err(|e| anyhow::anyhow!("Word 导出失败：{e}"))?;
    notes.extend(output.warnings.into_iter().map(|w| w.message));
    Ok(output.bytes)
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
            } if ["openui", "openui-lang", "oui"]
                .iter()
                .any(|token| lang.eq_ignore_ascii_case(token)) =>
            {
                match media::openui(code, false)
                    .and_then(|art| Ok((art.editable_uri(&media::openui_markup(code))?, art.size)))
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
                                    ("fig-alt".into(), "OpenUI 界面".into()),
                                ],
                                ..Default::default()
                            },
                        })
                    }
                    Err(e) => notes.push(e.to_string()),
                }
            }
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

fn word_span_table(raw: &str) -> Option<md2star_rs::options::SpanTable> {
    use crate::html_table::{self, RowSection, to_ast_inlines};
    use md2star_rs::options::{SpanCell, SpanRow, SpanTable, VMerge};

    if !html_table::is_table_html(raw) {
        return None;
    }
    let table = html_table::parse(raw).ok()?;
    let grid = table.grid();
    let mut rows = Vec::with_capacity(table.rows);
    for (r, grid_row) in grid.iter().enumerate() {
        let mut cells = Vec::new();
        let mut c = 0;
        while c < table.cols {
            if let Some(idx) = grid_row[c] {
                let cell = &table.cells[idx];
                if cell.col == c {
                    let colspan = cell.colspan.min(table.cols - c).max(1);
                    let vmerge = if cell.rowspan <= 1 {
                        VMerge::None
                    } else if cell.row == r {
                        VMerge::Restart
                    } else {
                        VMerge::Continue
                    };
                    cells.push(SpanCell {
                        colspan,
                        vmerge,
                        header: cell.header,
                        align: cell.effective_align(),
                        content: if vmerge == VMerge::Continue {
                            Vec::new()
                        } else {
                            let mut inlines = to_ast_inlines(&cell.runs);
                            for item in &mut inlines {
                                if let Inline::Math { display, .. } = item {
                                    *display = false;
                                }
                            }
                            inlines
                        },
                    });
                    c += colspan;
                    continue;
                }
            }
            cells.push(SpanCell {
                colspan: 1,
                vmerge: VMerge::None,
                header: false,
                align: md2star_rs::ast::Align::Default,
                content: Vec::new(),
            });
            c += 1;
        }
        rows.push(SpanRow {
            header: table.row_sections.get(r) == Some(&RowSection::Head),
            cells,
        });
    }
    Some(SpanTable {
        caption: table
            .caption
            .as_deref()
            .map(to_ast_inlines)
            .unwrap_or_default(),
        cols: table.cols,
        rows,
    })
}
