//! Resources owned by a document. Imports never write next to their sources.
//! Only referenced, locally generated image files are copied on Save As.
pub mod bundle;
mod document;
mod links;
mod managed;
use crate::media;
use anyhow::{Context, Result, ensure};
pub use document::{Images, Resolver};
pub use managed::{references, save};
use pulldown_cmark::{Event, Options, Parser, Tag};
use std::{
    collections::{HashMap, HashSet},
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

/// Resolve reference-style or embedded images from a converted document into
/// portable Markdown. Keep all code examples, alt text and non-image links.
pub fn extract(text: &mut String, base: &Path, notes: &mut Vec<String>) -> Result<Option<Scratch>> {
    if !text.contains("![") {
        return Ok(None);
    }
    let parser = Parser::new_ext(text, Options::ENABLE_TABLES | Options::ENABLE_FOOTNOTES);
    let mut resources = None::<Scratch>;
    enum Extracted {
        File(String),
        Markup(String),
    }
    let mut seen = HashMap::<String, Option<Extracted>>::new();
    let definitions = parser
        .reference_definitions()
        .iter()
        .filter(|(_, d)| d.dest.starts_with("data:image/"))
        .map(|(id, d)| (id.to_lowercase(), d.span.clone()))
        .collect::<HashMap<_, _>>();
    let mut edits = vec![];
    let mut total = 0usize;
    let mut consumed = HashSet::new();
    let mut links = HashSet::new();
    for (event, range) in parser.into_offset_iter() {
        if let Event::Start(Tag::Link { ref id, .. }) = event
            && !id.is_empty()
        {
            links.insert(id.to_lowercase());
        }
        let Event::Start(Tag::Image {
            dest_url,
            id,
            title,
            ..
        }) = event
        else {
            continue;
        };
        let url = dest_url.as_ref();
        if url.contains("://") || url.starts_with("//") || url.is_empty() {
            continue;
        }
        if !seen.contains_key(url) {
            ensure!(seen.len() < 4096, "文档包含过多图片，建议分章转换。");
            let path = match media::image_bytes(url, base).and_then(|data| {
                if let Some(markup) = media::embedded_markup(&data) {
                    return Ok((Some(markup), vec![]));
                }
                Ok((None, media::decode_picture(&data)?.png()?))
            }) {
                Ok((Some(markup), _)) => Some(Extracted::Markup(markup)),
                Ok((None, png)) => {
                    total += png.len();
                    ensure!(
                        total <= 512 * 1024 * 1024,
                        "图片解码后超过 512 MiB，请拆分文档。"
                    );
                    if resources.is_none() {
                        resources = Some(scratch()?);
                    }
                    Some(Extracted::File(store_png(
                        resources.as_ref().unwrap().path(),
                        &png,
                    )?))
                }
                Err(err) => {
                    if notes.len() < 16 {
                        notes.push(format!("部分配图没有导入：{err}"));
                    }
                    None
                }
            };
            seen.insert(url.to_owned(), path);
        }
        let src = match &seen[url] {
            Some(Extracted::File(src)) => src,
            Some(Extracted::Markup(markup)) => {
                edits.push((range, markup.clone()));
                if !id.is_empty() {
                    consumed.insert(id.to_lowercase());
                }
                continue;
            }
            None => continue,
        };
        let part = &text[range.clone()];
        let end = part
            .rfind("](")
            .or_else(|| part.rfind("]["))
            .unwrap_or_else(|| part.len().saturating_sub(1));
        let Some(alt) = part.get(2..end) else {
            continue;
        };
        let title = if title.is_empty() {
            String::new()
        } else {
            format!(" \"{}\"", title.replace('"', "\\\""))
        };
        edits.push((range, format!("![{alt}]({src}{title})")));
        if !id.is_empty() {
            consumed.insert(id.to_lowercase());
        }
    }
    for id in consumed.difference(&links) {
        if let Some(span) = definitions.get(id) {
            edits.push((span.clone(), String::new()));
        }
    }
    if !edits.is_empty() {
        edits.sort_unstable_by_key(|(r, _)| (r.start, std::cmp::Reverse(r.end)));
        let mut out = String::new();
        let mut last = 0;
        for (r, replacement) in edits {
            if r.start < last {
                continue;
            }
            out.push_str(&text[last..r.start]);
            out.push_str(&replacement);
            last = r.end;
        }
        out.push_str(&text[last..]);
        out.truncate(out.trim_end().len());
        out.push('\n');
        *text = out;
    }
    Ok(resources)
}
