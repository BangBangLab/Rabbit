//! Open a source snapshot and keep any private images alive for bundle or split.
use anyhow::{Result, ensure};
use rabbit_markdown::{
    assets::Images,
    buffer::Buffer,
    convert::{self, Format, pdf::PdfImport},
    storage,
};
use std::path::Path;

pub(super) fn source_document(src: &Path, options: Option<PdfImport>) -> Result<(Buffer, Images)> {
    if convert::needs_import(src) {
        let imported = if let Some(options) = options {
            convert::pdf::PdfSource::open(src)?.import(src, &options)?
        } else {
            convert::import(src)?
        };
        for note in &imported.notes {
            eprintln!("提示 · {note}");
        }
        let images = imported.images(src)?;
        Ok((Buffer::new(imported.text), images))
    } else {
        ensure!(
            Format::from_path(src)? == Format::Markdown,
            "请选择 Markdown 或纯文本文件。"
        );
        Ok((
            storage::open(src)?.buffer,
            Images::new(storage::parent(src)),
        ))
    }
}
