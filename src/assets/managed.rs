//! Copy only managed filenames. Never enumerate the user's image directory.
use super::links;
use super::{Resolver, folder};
use crate::{buffer::Buffer, storage};
use anyhow::{Result, ensure};
use std::{collections::HashSet, path::Path};
pub(super) fn name(url: &str) -> Option<&str> {
    let file = url
        .strip_prefix("./")
        .unwrap_or(url)
        .strip_prefix("rabbit-assets/")?;
    let file = file.split(['?', '#']).next()?;
    let token = file.strip_suffix(".png")?;
    let token = token
        .strip_prefix("image-")
        .or_else(|| token.strip_prefix("figure-"))?;
    if !(1..=96).contains(&token.len())
        || !token
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
    {
        return None;
    }
    Some(file)
}

/// The original-page links produced by OCR count as references too. Inline
/// code and examples inside fenced blocks must not publish deleted pictures.
pub fn references(buf: &Buffer) -> Result<HashSet<String>> {
    Ok(links::collect(buf, links::Kind::Managed, |_| Ok(()))?
        .into_iter()
        .collect())
}

pub fn save(base: &Path, dest: &Path, buf: &Buffer) -> Result<()> {
    Resolver::from(base).copy_to(dest, buf)
}

pub(super) fn copy_one(base: &Path, dest: &Path, name: &str) -> Result<bool> {
    if base.as_os_str().is_empty() {
        return Ok(false);
    }
    let source = base.join("rabbit-assets");
    let src = source.join(name);
    if !src.try_exists()? {
        return Ok(false);
    }
    ensure!(
        source.symlink_metadata()?.file_type().is_dir()
            && source.canonicalize()?.starts_with(base.canonicalize()?),
        "不复制文档目录以外的图片。"
    );
    let meta = src.symlink_metadata()?;
    ensure!(
        meta.file_type().is_file() && meta.len() <= 64 * 1024 * 1024,
        "图片文件过大或路径异常：{name}"
    );
    let target = folder(dest)?;
    let path = target.join(name);
    if path.try_exists()? {
        ensure!(
            path.symlink_metadata()?.file_type().is_file()
                && path.metadata()?.len() == meta.len()
                && std::fs::read(&path)? == std::fs::read(&src)?,
            "目标目录包含同名的不同图片 {name}，请另选目录。"
        );
    } else {
        let mut tmp = tempfile::NamedTempFile::new_in(storage::parent(&path))?;
        let count = std::io::copy(&mut std::fs::File::open(&src)?, &mut tmp)?;
        ensure!(count == meta.len(), "复制期间原图片已更改，请重试。");
        tmp.as_file().sync_all()?;
        tmp.persist_noclobber(path)?;
    }
    Ok(true)
}
