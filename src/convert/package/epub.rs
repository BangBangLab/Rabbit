//! EPUB 2 and 3. The OPF spine determines reading order, not the directory
//! listing or the alphabetical order of filenames.
use super::*;
use crate::{
    convert::html,
    syntax::{anchor_name, decode_fragment},
};
use pulldown_cmark::{Event, Options, Parser, Tag};
use std::{collections::HashSet, ops::Range};

struct Chapter {
    file: String,
    body: String,
    changes: Vec<(Range<usize>, String)>,
}
fn parser(s: &str) -> Parser<'_> {
    Parser::new_ext(
        s,
        Options::ENABLE_HEADING_ATTRIBUTES
            | Options::ENABLE_MATH
            | Options::ENABLE_TABLES
            | Options::ENABLE_FOOTNOTES,
    )
}
fn key(file: &str, fragment: &str) -> String {
    format!("{file}#{}", decode_fragment(fragment))
}
fn collection(opf: &Document<'_>, manifest: &str) -> Result<Vec<String>> {
    let items = opf
        .descendants()
        .filter(|n| is(*n, "item"))
        .filter_map(|n| {
            let media = attr(n, "media-type")?;
            let nav = attr(n, "properties")
                .unwrap_or("")
                .split_whitespace()
                .any(|p| p == "nav");
            if !matches!(media, "application/xhtml+xml" | "text/html") || nav {
                return None;
            }
            Some((attr(n, "id")?, path(manifest, attr(n, "href")?)?))
        })
        .collect::<HashMap<_, _>>();
    let mut files = Vec::new();
    let mut used = HashSet::new();
    for n in opf.descendants().filter(|n| is(*n, "itemref")) {
        if attr(n, "linear") == Some("no") {
            continue;
        }
        if let Some(file) = attr(n, "idref").and_then(|id| items.get(id))
            && used.insert(file)
        {
            files.push(file.clone());
        }
    }
    ensure!(!files.is_empty(), "电子书没有可读取的 XHTML 正文章节。");
    ensure!(files.len() <= 8192, "电子书章节过多。");
    Ok(files)
}
pub(super) fn read(book: &mut Package<'_>) -> Result<String> {
    let container = book.zip.text("META-INF/container.xml")?;
    let doc = xml(&container)?;
    let manifest = doc
        .descendants()
        .find(|n| is(*n, "rootfile"))
        .and_then(|n| attr(n, "full-path"))
        .and_then(|s| path("", s))
        .context("没有找到电子书清单")?;
    let raw = book.zip.text(&manifest)?;
    let opf = xml(&raw)?;
    let title = opf
        .descendants()
        .find(|n| is(*n, "title"))
        .map(text)
        .unwrap_or_default();
    let files = collection(&opf, &manifest)?;
    let mut total = 0;
    let mut chapters = Vec::new();
    let mut anchors = HashMap::new();
    for (index, file) in files.into_iter().enumerate() {
        let data = book.zip.bytes(&file, 32 * 1024 * 1024)?;
        let body = html::read(&data).with_context(|| format!("无法读取章节 {file}"))?;
        if body.trim().is_empty() {
            continue;
        }
        total += body.len();
        ensure!(total <= 96 * 1024 * 1024, "电子书正文超过 96 MiB，请拆分。");
        let mut changes = vec![];
        let name = format!("epub-{}", index + 1);
        anchors.insert(key(&file, ""), name.clone());
        let mut count = 0;
        for (e, r) in parser(&body).into_offset_iter() {
            let Event::Start(Tag::Heading { level, id, .. }) = e else {
                continue;
            };
            let target = if count == 0 {
                name.clone()
            } else {
                format!("{name}-{}", count + 1)
            };
            count += 1;
            let heading = body[r.clone()].trim_end();
            let n = heading.bytes().take_while(|&c| c == b'#').count();
            if n == 0 {
                continue;
            }
            changes.push((
                r.start..r.start + n,
                "#".repeat((level as usize + 1).min(6)),
            ));
            let pos = if id.is_some() {
                heading.rfind(" {#").unwrap_or(heading.len())
            } else {
                heading.len()
            };
            changes.push((
                r.start + pos..r.start + heading.len(),
                format!(" {{#{target}}}"),
            ));
            if let Some(id) = id {
                anchors.insert(key(&file, &id), target.clone());
            }
            anchors
                .entry(key(&file, &anchor_name(heading[n..pos].trim())))
                .or_insert(target);
        }
        if count == 0 {
            changes.push((0..0, format!("## 第 {} 节 {{#{name}}}\n\n", index + 1)));
        }
        chapters.push(Chapter {
            file,
            body,
            changes,
        });
    }
    ensure!(!chapters.is_empty(), "电子书中没有可读取的正文。");
    let mut out = String::new();
    if !title.trim().is_empty() {
        writeln!(out, "# {}\n", literal(title.trim()))?;
    }
    book.notes
        .push(format!("已按阅读顺序导入 {} 个章节。", chapters.len()));
    for Chapter {
        file,
        body,
        mut changes,
    } in chapters
    {
        for (e, r) in parser(&body).into_offset_iter() {
            match e {
                Event::Start(Tag::Image { dest_url, .. }) => {
                    let alt = body[r.clone()]
                        .strip_prefix("![")
                        .and_then(|s| s.split_once("]("))
                        .map_or("", |(alt, _)| alt);
                    let image = if dest_url.starts_with("data:image/") {
                        book.data_image(&dest_url, alt)
                    } else {
                        let src = path(&file, &dest_url);
                        book.image(src.as_deref(), alt)
                    };
                    changes.push((r, image));
                }
                Event::Start(Tag::Link { dest_url, .. }) => {
                    if let Some(part) = path(&file, &dest_url) {
                        let fragment = dest_url.split_once('#').map_or("", |(_, id)| id);
                        if let Some(id) = anchors
                            .get(&key(&part, fragment))
                            .or_else(|| anchors.get(&key(&part, "")))
                            && let Some(mark) = body[r.clone()].rfind("](")
                        {
                            changes.push((r.start + mark + 2..r.end - 1, format!("#{id}")));
                        }
                    } else if !crate::convert::safe_link(&dest_url)
                        && let Some(mark) = body[r.clone()].rfind("](")
                    {
                        changes.push((r.start + mark + 2..r.end - 1, String::from("#")));
                    }
                }
                _ => {}
            }
        }
        changes.sort_by_key(|(r, _)| r.start);
        let mut pos = 0;
        for (r, insert) in changes {
            if r.start < pos {
                continue;
            }
            out.push_str(&body[pos..r.start]);
            out.push_str(&insert);
            pos = r.end;
        }
        out.push_str(&body[pos..]);
        out.truncate(out.trim_end().len());
        out.push_str("\n\n");
        ensure!(out.len() <= 96 * 1024 * 1024, "电子书过大。");
    }
    out.pop();
    Ok(out)
}
