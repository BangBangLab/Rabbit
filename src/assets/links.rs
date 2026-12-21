//! Find the image URLs a Markdown reader will see. A reference definition
//! alone does not authorize copying a file. Very large documents are parsed
//! in bounded sections with a small, shared reference-definition index.
use super::managed;
use crate::{
    buffer::Buffer,
    syntax::{
        normalized_id,
        stream::{self, Protected},
    },
};
use anyhow::{Context, Result, ensure};
use pulldown_cmark::{BrokenLink, Event, Options, Parser, Tag};
use std::{
    collections::{BTreeSet, HashMap},
    ops::Range,
};

const MIB: usize = 1024 * 1024;
const CHUNK: usize = 2 * MIB;
const WHOLE: usize = 8 * MIB;
const MAX_LINKS: usize = 16_384;

/// Mark only regions that can contain links. Skip long fenced blocks so a
/// hundred-megabyte code sample cannot force the parser to allocate its body.
fn parts(buf: &Buffer, poll: &impl Fn(usize) -> Result<()>) -> Result<Vec<Range<usize>>> {
    if buf.len() <= WHOLE {
        return Ok(std::iter::once(0..buf.len()).collect());
    }
    let mut ranges = Vec::new();
    let mut start = 0;
    let mut any = false;
    let mut protected: Option<(usize, Protected)> = None;
    let mut after_block = false;
    let mut push = |mut begin: usize, end: usize| {
        // A single enormous physical line is the only ordinary way to exceed
        // WHOLE here. Overlap covers a link straddling the arbitrary cut.
        while end - begin > WHOLE {
            let edge = buf.floor(begin + WHOLE);
            ranges.push(begin..edge);
            begin = buf.floor(edge - 16 * 1024);
        }
        if begin < end {
            ranges.push(begin..end);
        }
    };
    stream::prefixes(buf, poll, |at, _, raw, complete| {
        if after_block {
            start = at;
            after_block = false;
        }
        let s = raw.trim();
        if let Some((block_at, block)) = &protected {
            if block.expired(at) {
                protected = None;
            } else {
                if block.end(s, complete) {
                    if at - *block_at > CHUNK {
                        if any {
                            push(start, *block_at);
                        }
                        any = false;
                        after_block = true;
                    }
                    protected = None;
                }
                return Ok(());
            }
        }
        if at - start >= CHUNK && (s.is_empty() || at - start >= 2 * CHUNK) {
            if any {
                push(start, at);
            }
            start = at;
            any = false;
        }
        if let Some(block) = Protected::begin(at, s, buf) {
            protected = Some((at, block));
        } else {
            any |= !complete || raw.contains('[');
        }
        Ok(())
    })?;
    if any && !after_block {
        push(start, protected.map_or(buf.len(), |(at, _)| at));
    }
    Ok(ranges)
}

pub(super) fn options() -> Options {
    Options::ENABLE_TABLES
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_MATH
        | Options::ENABLE_YAML_STYLE_METADATA_BLOCKS
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Managed,
    Pictures,
}

pub(super) fn collect(
    buf: &Buffer,
    kind: Kind,
    poll: impl Fn(usize) -> Result<()>,
) -> Result<BTreeSet<String>> {
    ensure!(buf.writable(), "文稿不可读，无法核对配图。");
    let ranges = parts(buf, &poll)?;
    let mut definitions = HashMap::<String, String>::new();
    let mut bytes = 0;
    let read = |range: &Range<usize>| -> Result<String> {
        poll(range.start)?;
        String::from_utf8(buf.try_bytes(range.clone())?).context("原文包含无效的 UTF-8 字符。")
    };
    if ranges.len() > 1 {
        for range in &ranges {
            let section = read(range)?;
            if !section.contains("]:") {
                continue;
            }
            for (label, definition) in Parser::new_ext(&section, options())
                .reference_definitions()
                .iter()
            {
                let key = normalized_id(label);
                if !definitions.contains_key(&key) {
                    bytes += key.len() + definition.dest.len();
                    ensure!(
                        definitions.len() < 100_000 && bytes <= 24 * MIB,
                        "图片引用索引过大，请分章处理。"
                    );
                    definitions.insert(key, definition.dest.to_string());
                }
            }
        }
    }
    let mut urls = BTreeSet::new();
    let mut total = 0usize;
    for range in &ranges {
        let text = read(range)?;
        if !text.contains('[')
            || (kind == Kind::Managed && definitions.is_empty() && !text.contains("rabbit-assets/"))
        {
            continue;
        }
        let resolve = |link: BrokenLink<'_>| {
            let url = definitions.get(&normalized_id(&link.reference))?;
            Some((url.as_str().into(), "".into()))
        };
        for event in Parser::new_with_broken_link_callback(&text, options(), Some(resolve)) {
            let (dest_url, id, image) = match event {
                Event::Start(Tag::Image { dest_url, id, .. }) => (dest_url, id, true),
                Event::Start(Tag::Link { dest_url, id, .. }) => (dest_url, id, false),
                _ => continue,
            };
            let url = if !id.is_empty() && !definitions.is_empty() {
                definitions
                    .get(&normalized_id(&id))
                    .map_or(dest_url.as_ref(), String::as_str)
            } else {
                dest_url.as_ref()
            };
            let managed = managed::name(url);
            let item = match kind {
                Kind::Managed => {
                    if let Some(name) = managed {
                        name
                    } else {
                        continue;
                    }
                }
                // OCR uses normal links to retained page images. Ordinary
                // hyperlinks to files are deliberately outside this scope.
                Kind::Pictures
                    if (image || managed.is_some()) && !url.starts_with("data:image/") =>
                {
                    url
                }
                Kind::Pictures => continue,
            };
            if !urls.contains(item) {
                total += item.len();
                ensure!(
                    urls.len() < MAX_LINKS && total <= 24 * MIB,
                    "文稿包含过多图片，请分章处理。"
                );
                urls.insert(item.to_owned());
            }
        }
    }
    poll(buf.len())?;
    Ok(urls)
}
