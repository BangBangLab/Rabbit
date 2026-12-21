//! Resources owned by a document. Imports never write next to their sources.
//! Only referenced, locally generated image files are copied on Save As.
pub mod bundle;
mod document;
mod import;
mod links;
mod managed;
use anyhow::{Context, Result, ensure};
pub use document::{Images, Resolver};
pub(crate) use import::ImportImages;
pub use import::extract;
pub use managed::{references, save};
use std::{
    io::Write,
    path::{Path, PathBuf},
    sync::Arc,
};
use tempfile::TempDir;

pub type Scratch = Arc<TempDir>;
pub fn scratch() -> Result<Scratch> {
    Ok(Arc::new(
        tempfile::Builder::new()
            .prefix("rabbit-resources-")
            .tempdir()?,
    ))
}
pub(crate) fn folder(base: &Path) -> Result<PathBuf> {
    let dir = base.join("rabbit-assets");
    std::fs::create_dir_all(&dir).context("无法创建图片文件夹")?;
    ensure!(
        dir.canonicalize()?.starts_with(base.canonicalize()?),
        "图片目录不能指向文档目录以外的位置。"
    );
    Ok(dir)
}

pub fn store_png(base: &Path, png: &[u8]) -> Result<String> {
    let dir = folder(base)?;
    let mut tmp = tempfile::Builder::new()
        .prefix("image-")
        .suffix(".png")
        .tempfile_in(dir)?;
    tmp.write_all(png)?;
    tmp.as_file().sync_all()?;
    let (_, path) = tmp.keep()?;
    Ok(format!(
        "rabbit-assets/{}",
        path.file_name().unwrap().to_string_lossy()
    ))
}
