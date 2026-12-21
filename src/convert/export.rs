//! Validate the snapshot and publish the completed export atomically.
use super::{Format, html, latex, normalize_for, pdf, prepare, word};
use crate::{assets, storage};
use anyhow::{Result, ensure};
use std::path::Path;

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
    if format == Format::Html {
        let normalized = normalize_for(markdown, true);
        let output = html::render(&normalized, base, &mut notes, false, None);
        storage::atomic_write(target, expected, |w| {
            w.write_all(output.as_bytes())?;
            Ok(())
        })?;
        return Ok(notes);
    }
    let doc = prepare::document(markdown, &mut notes)?;
    let bytes = match format {
        Format::Word => word::write(doc, base, &mut notes)?,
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
