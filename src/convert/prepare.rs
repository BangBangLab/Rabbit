//! Prepare a document for the AST-based writers, including PDF previews.
use crate::syntax;
use anyhow::Result;
use md2star_rs::ast::{Block, Document, Inline};

pub(super) fn document(markdown: impl AsRef<str>, notes: &mut Vec<String>) -> Result<Document> {
    let normalized = super::normalize(markdown.as_ref());
    // PDF preview passes its owned snapshot. Release it before building the AST.
    drop(markdown);
    let mut doc = md2star_rs::reader::checked_read(&normalized).map_err(anyhow::Error::msg)?;
    // A Markdown file cannot opt into reading arbitrary local bibliography files.
    doc.meta.bibliography.clear();
    doc.meta.csl = None;
    prepare_contents(&mut doc, notes);
    Ok(doc)
}

// A long outline repeated at every line can otherwise make document
// conversion quadratic. Keep the first marker and bound repeated expansions.
fn prepare_contents(doc: &mut Document, notes: &mut Vec<String>) {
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
