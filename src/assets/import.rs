//! Extract embedded and relative images into a single private directory.
//! PDF proofs are saved before the Markdown is assembled. Their URLs share
//! the image cache and the same limits as ordinary document illustrations.
use super::{Scratch, scratch, store_png};
use crate::media;
use anyhow::{Result, ensure};
use pulldown_cmark::{Event, Options, Parser, Tag};
use std::{
    collections::{HashMap, HashSet},
    path::Path,
};

enum Extracted {
    File(String),
    Markup(String),
}

#[derive(Default)]
pub(crate) struct ImportImages {
    resources: Option<Scratch>,
    seen: HashMap<String, Option<Extracted>>,
    proofs: Vec<(u32, String)>,
    total: usize,
}

/// Resolve reference-style or embedded images from a converted document into
/// portable Markdown. Keep all code examples, alt text and non-image links.
pub fn extract(text: &mut String, base: &Path, notes: &mut Vec<String>) -> Result<Option<Scratch>> {
    ImportImages::default().extract(text, base, notes)
}

impl ImportImages {
    fn resolve(
        &mut self,
        url: &str,
        base: &Path,
        notes: &mut Vec<String>,
    ) -> Result<Option<&Extracted>> {
        if !self.seen.contains_key(url) {
            ensure!(self.seen.len() < 4096, "文档包含过多图片，建议分章转换。");
            let path = match media::image_bytes(url, base).and_then(|data| {
                if let Some(markup) = media::embedded_markup(&data) {
                    return Ok((Some(markup), vec![]));
                }
                Ok((None, media::decode_picture(&data)?.png()?))
            }) {
                Ok((Some(markup), _)) => Some(Extracted::Markup(markup)),
                Ok((None, png)) => {
                    self.total += png.len();
                    ensure!(
                        self.total <= 512 * 1024 * 1024,
                        "图片解码后超过 512 MiB，请拆分文档。"
                    );
                    if self.resources.is_none() {
                        self.resources = Some(scratch()?);
                    }
                    Some(Extracted::File(store_png(
                        self.resources.as_ref().unwrap().path(),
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
            self.seen.insert(url.to_owned(), path);
        }
        Ok(self.seen[url].as_ref())
    }

    /// Only a successfully extracted PNG can become an original-page link.
    pub(crate) fn proof(&mut self, uri: &str, notes: &mut Vec<String>) -> Result<Option<&str>> {
        ensure!(uri.starts_with("data:image/png;base64,"), "核对图格式无效");
        match self.resolve(uri, Path::new(""), notes)? {
            Some(Extracted::File(path)) => Ok(Some(path)),
            _ => Ok(None),
        }
    }

    /// One image may be reused on several pages. Keep the exact generated
    /// links, so seeing one page's link cannot hide the loss of another.
    pub(crate) fn record_proof(&mut self, page: u32, link: String) {
        self.proofs.push((page, link));
    }

    pub(crate) fn extract(
        mut self,
        text: &mut String,
        base: &Path,
        notes: &mut Vec<String>,
    ) -> Result<Option<Scratch>> {
        if self.proofs.is_empty() && !text.contains("![") {
            return Ok(self.resources);
        }
        // Use the same Markdown rules as Save As for documents with scans.
        // Check the assembled document in the existing image extraction pass.
        let mut proofs = std::mem::take(&mut self.proofs);
        proofs.sort_by_key(|(page, _)| *page);
        let mut hidden = proofs
            .iter()
            .map(|(_, link)| link.as_str())
            .collect::<HashSet<_>>();
        let options = if proofs.is_empty() {
            Options::ENABLE_TABLES | Options::ENABLE_FOOTNOTES
        } else {
            super::links::options()
        };
        let parser = Parser::new_ext(text, options);
        let definitions = parser
            .reference_definitions()
            .iter()
            .filter(|(_, d)| d.dest.starts_with("data:image/"))
            .map(|(id, d)| (id.to_lowercase(), d.span.clone()))
            .collect::<HashMap<_, _>>();
        let mut edits = vec![];
        let mut consumed = HashSet::new();
        let mut links = HashSet::new();
        for (event, range) in parser.into_offset_iter() {
            if let Event::Start(Tag::Link { id, .. }) = event {
                if !hidden.is_empty() {
                    hidden.remove(&text[range]);
                }
                if !id.is_empty() {
                    links.insert(id.to_lowercase());
                }
                continue;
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
            let src = match self.resolve(url, base, notes)? {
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
        let mut out = String::new();
        if !hidden.is_empty() {
            // A preceding page can leave a fence, raw HTML or YAML open.
            // Re-expose only our own missing links without editing that block.
            for (_, link) in &proofs {
                if hidden.remove(link.as_str()) {
                    out.push_str(link);
                    out.push_str("\n\n");
                }
            }
        }
        if edits.is_empty() {
            if !out.is_empty() {
                text.insert_str(0, &out);
            }
        } else {
            edits.sort_unstable_by_key(|(r, _)| (r.start, std::cmp::Reverse(r.end)));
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
        Ok(self.resources)
    }
}
