//! Dispatch source formats and bind extracted assets to the imported text.
use super::{
    SHEET_INPUTS, data, ext, html, latex, needs_import, normalize::normalize_headings, package,
    pdf, read_pdf, scans, word,
};
use crate::{assets, storage};
use anyhow::{Result, ensure};
use std::path::Path;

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

    /// Pin generated images for a document or background export. An import
    /// with private assets may only resolve filenames registered by attach.
    pub fn images(&self, source: &Path) -> Result<assets::Images> {
        if let Some(dir) = &self.resources {
            let mut images = assets::Images::default();
            images.attach(dir.clone())?;
            Ok(images)
        } else {
            Ok(assets::Images::new(storage::parent(source)))
        }
    }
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
pub(super) fn finish_import(
    path: &Path,
    mut text: String,
    mut notes: Vec<String>,
) -> Result<Imported> {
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
