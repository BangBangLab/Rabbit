//! File-based assets in office and e-book containers are resolved exclusively
//! inside the archive, even when an image or a relationship is missing.
use super::{
    Imported,
    archive::{Archive, xml},
};
use crate::{assets, media, syntax::literal};
use anyhow::{Context, Result, ensure};
use roxmltree::{Document, Node};
use std::{collections::HashMap, fmt::Write as _};

mod epub;
mod opendocument;
mod slides;

struct Package<'a> {
    zip: Archive<'a>,
    assets: assets::Scratch,
    pictures: HashMap<String, Option<String>>,
    bytes: usize,
    skipped: usize,
    notes: Vec<String>,
}

pub(super) fn read(bytes: &[u8], kind: &str) -> Result<Imported> {
    let mut package = Package {
        zip: Archive::open(bytes)?,
        assets: assets::scratch()?,
        pictures: HashMap::new(),
        bytes: 0,
        skipped: 0,
        notes: vec![],
    };
    let text = match kind {
        "epub" => epub::read(&mut package)?,
        "odt" | "odp" => opendocument::read(&mut package, kind == "odp")?,
        "pptx" | "pptm" => slides::read(&mut package)?,
        _ => anyhow::bail!("暂不支持该文档格式"),
    };
    ensure!(!text.trim().is_empty(), "文档中没有可读内容。");
    if package.skipped > 0 {
        package.notes.push(format!(
            "有 {} 处图片引用不可用，已保留文字说明。",
            package.skipped
        ));
    }
    Ok(Imported {
        text,
        notes: package.notes,
        resources: Some(package.assets),
    })
}

fn path(base: &str, target: &str) -> Option<String> {
    if target.starts_with("//") || target.len() > 8192 {
        return None;
    }
    let raw = target.split(['#', '?']).next()?;
    if raw.is_empty() {
        return Some(base.to_string());
    }
    let decoded = percent_encoding::percent_decode_str(raw)
        .decode_utf8()
        .ok()?;
    if decoded.contains(['\\', ':'])
        || decoded.starts_with("//")
        || decoded.chars().any(char::is_control)
    {
        return None;
    }
    let mut parts = Vec::new();
    if !decoded.starts_with('/')
        && let Some((parent, _)) = base.rsplit_once('/')
    {
        parts.extend(parent.split('/'));
    }
    for segment in decoded.split('/') {
        match segment {
            "." | "" => {}
            ".." => {
                parts.pop()?;
            }
            part => parts.push(part),
        }
    }
    let result = parts.join("/");
    (!result.is_empty()).then_some(result)
}

fn attr<'n>(n: Node<'n, '_>, name: &str) -> Option<&'n str> {
    n.attributes().find(|a| a.name() == name).map(|a| a.value())
}
fn is(n: Node<'_, '_>, name: &str) -> bool {
    n.is_element() && n.tag_name().name() == name
}
fn text(n: Node<'_, '_>) -> String {
    n.descendants()
        .filter(|x| x.is_text())
        .filter_map(|x| x.text())
        .collect()
}

fn table(rows: Vec<Vec<String>>) -> Result<String> {
    let width = rows.iter().map(Vec::len).max().unwrap_or_default();
    ensure!(
        width <= 1024 && width * rows.len() <= 2_000_000,
        "表格展开范围过大。"
    );
    if width == 0 {
        return Ok(String::new());
    }
    let mut table = String::new();
    for (index, row) in rows.iter().enumerate() {
        table.push('|');
        for col in 0..width {
            table.push(' ');
            if let Some(cell) = row.get(col) {
                let mut escaped = false;
                for c in cell.trim().chars() {
                    match c {
                        '\n' => table.push_str("<br>"),
                        '|' if !escaped => table.push_str(r"\|"),
                        _ => table.push(c),
                    }
                    escaped = c == '\\' && !escaped;
                }
            }
            table.push_str(" |");
        }
        table.push('\n');
        if index == 0 {
            writeln!(table, "|{}", " --- |".repeat(width))?;
        }
        ensure!(table.len() <= 64 * 1024 * 1024, "表格内容过大。");
    }
    Ok(table)
}
fn styled(raw: &str, markers: &str) -> String {
    let s = raw.trim();
    if markers.is_empty() || s.is_empty() {
        return raw.to_owned();
    }
    format!(
        "{}{markers}{s}{}{}",
        &raw[..raw.len() - raw.trim_start().len()],
        markers.chars().rev().collect::<String>(),
        &raw[raw.trim_end().len()..]
    )
}
fn link(text: &str, url: &str) -> String {
    if super::safe_link(url) {
        let url = url
            .replace('(', "%28")
            .replace(')', "%29")
            .replace('|', "%7C")
            .replace(' ', "%20");
        format!("[{text}]({url})")
    } else {
        text.to_owned()
    }
}

impl Package<'_> {
    fn image(&mut self, name: Option<&str>, alt: &str) -> String {
        let caption = literal(if alt.is_empty() { "图片" } else { alt });
        let Some(name) = name.filter(|s| !s.is_empty()) else {
            self.skipped += 1;
            return caption;
        };
        if !self.pictures.contains_key(name) && self.pictures.len() < 4096 && name.len() <= 8192 {
            let stored = self.store(name).ok();
            self.pictures.insert(name.to_owned(), stored);
        }
        if let Some(Some(url)) = self.pictures.get(name) {
            if url.starts_with("rabbit-assets/") {
                format!("![{caption}]({url})")
            } else {
                url.to_owned()
            }
        } else {
            self.skipped += 1;
            caption
        }
    }
    fn store(&mut self, name: &str) -> Result<String> {
        let data = self.zip.bytes(name, 32 * 1024 * 1024)?;
        self.store_image(&data)
    }
    fn data_image(&mut self, uri: &str, alt: &str) -> String {
        if let Some(path) = media::image_bytes(uri, self.assets.path())
            .ok()
            .and_then(|data| self.store_image(&data).ok())
        {
            if path.starts_with("rabbit-assets/") {
                return format!("![{}]({path})", literal(alt));
            }
            return path;
        }
        self.skipped += 1;
        literal(alt)
    }
    fn store_image(&mut self, data: &[u8]) -> Result<String> {
        if let Some(markup) = media::embedded_markup(data) {
            return Ok(markup);
        }
        let png = media::decode_picture(data)?.png()?;
        self.bytes += png.len();
        ensure!(self.bytes <= 512 * 1024 * 1024, "配图过多");
        assets::store_png(self.assets.path(), &png)
    }
}
