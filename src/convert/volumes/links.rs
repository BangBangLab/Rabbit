//! Resolve global heading names to the actual local fragment of a particular
//! part. Reference definitions use source ranges and are read on demand.
use super::*;
use crate::syntax::{self, Anchors, normalized_id as label};
use pulldown_cmark::{BrokenLink, Event, Options, Parser, Tag, TagEnd};
use std::collections::{HashMap, HashSet};
use std::fmt::Write as _;

const MAX_ENTRIES: usize = 100_000;
const MAX_BYTES: usize = 24 * 1024 * 1024;
#[derive(Default)]
pub(super) struct Catalogue {
    targets: HashMap<String, (usize, String)>,
    definitions: HashMap<String, (usize, Range<usize>)>,
    memory: usize,
    limited: bool,
}

impl Catalogue {
    fn over_limit(&mut self) -> bool {
        if self.targets.len() + self.definitions.len() >= MAX_ENTRIES || self.memory >= MAX_BYTES {
            self.limited = true;
        }
        self.limited
    }
    fn store(&mut self, key: String, part: usize, at: usize, span: Range<usize>) {
        if self.over_limit() {
            return;
        }
        self.memory += key.len();
        self.definitions
            .entry(key)
            .or_insert((part, at + span.start..at + span.end));
    }
    pub(super) fn new(
        buf: &Buffer,
        parts: &[Part],
        format: Format,
        progress: &Progress,
        notes: &mut Vec<String>,
    ) -> Result<Self> {
        let mut book = Self::default();
        if format == Format::Markdown || parts.len() == 1 {
            return Ok(book);
        }
        let mut global = Anchors::default();
        for (i, part) in parts.iter().enumerate() {
            progress.set(Stage::Linking(i + 1, parts.len()))?;
            if book.over_limit() {
                break;
            }
            let headings = format == Format::Html && !part.title.is_empty();
            if !headings && !part.definitions {
                continue;
            }
            let text = buf.slice(part.range.clone()).full_text()?;
            if part.definitions {
                let parser = Parser::new_ext(&text, super::super::html::options());
                for (name, def) in parser.reference_definitions().iter() {
                    book.store(label(name), i, part.range.start, def.span.clone());
                }
                if text.contains("[^") {
                    for (event, span) in parser.into_offset_iter() {
                        if let Event::Start(Tag::FootnoteDefinition(id)) = event {
                            book.store(format!("^{}", label(&id)), i, part.range.start, span);
                        }
                    }
                }
            }
            if headings {
                let normalized = super::super::normalize_for(&text, true);
                let mut local = Anchors::default();
                let mut current = None;
                let mut name = String::new();
                for event in Parser::new_ext(&normalized, super::super::html::options()) {
                    match event {
                        Event::Start(Tag::Heading { id, .. }) => {
                            current = Some(id);
                            name.clear();
                        }
                        Event::Text(t)
                        | Event::Code(t)
                        | Event::InlineMath(t)
                        | Event::DisplayMath(t)
                            if current.is_some() =>
                        {
                            name.push_str(&t)
                        }
                        Event::End(TagEnd::Heading(_)) => {
                            if book.over_limit() {
                                break;
                            }
                            let id = current.take().flatten();
                            let key = global.unique(&name, id.as_deref());
                            let dest = local.unique(&name, id.as_deref());
                            book.memory += key.len() + dest.len();
                            book.targets.insert(key, (i, dest));
                        }
                        _ => {}
                    }
                }
            }
        }
        if book.limited {
            notes.push("部分标题或引用超出跨卷索引容量，请核对后续分卷的链接与脚注。".into());
        }
        Ok(book)
    }
    /// Append only missing definitions actually used by this part, including
    /// references from other notes. Do not duplicate them in Markdown mode.
    pub(super) fn materialize(&self, buf: &Buffer, part: usize, text: &mut String) -> Result<()> {
        if self.definitions.is_empty() || !text.contains('[') {
            return Ok(());
        }
        let original = text.len();
        let mut scan = 0;
        let mut emitted = HashSet::new();
        loop {
            let mut needed = vec![];
            let mut footnotes = vec![];
            let mut missing = |link: BrokenLink<'_>| {
                let key = label(&link.reference);
                if self.definitions.contains_key(&key) {
                    needed.push(key);
                }
                None
            };
            let opts = super::super::html::options() | Options::ENABLE_OLD_FOOTNOTES;
            let parser =
                Parser::new_with_broken_link_callback(&text[scan..], opts, Some(&mut missing));
            for event in parser {
                if let Event::FootnoteReference(id) = event {
                    footnotes.push(format!("^{}", label(&id)));
                }
            }
            scan = text.len();
            for key in needed.into_iter().chain(footnotes) {
                let Some((owner, span)) = self.definitions.get(&key) else {
                    continue;
                };
                if *owner == part || !emitted.insert(key) {
                    continue;
                }
                ensure!(
                    text.len() - original + span.len() <= 8 * 1024 * 1024,
                    "单卷引用的额外脚注和参考链接超过 8 MiB。"
                );
                text.push_str("\n\n");
                text.push_str(&buf.slice(span.clone()).full_text()?);
                text.push('\n');
            }
            if scan == text.len() {
                break;
            }
        }
        Ok(())
    }
}
#[derive(Clone, Copy)]
pub(in crate::convert) struct Page<'a> {
    pub(super) book: &'a Catalogue,
    pub(super) at: usize,
    pub(super) total: usize,
}
impl Page<'_> {
    pub(in crate::convert) fn resolve(self, url: &str) -> Option<String> {
        let key = syntax::decode_fragment(url.strip_prefix('#')?);
        let (part, local) = self.book.targets.get(key.as_ref())?;
        let dest = if *part == self.at {
            String::new()
        } else {
            filename(*part, Format::Html)
        };
        Some(format!("{dest}#{local}"))
    }
    pub(in crate::convert) fn navigation(self, out: &mut String) {
        out.push_str(r#"<nav class="rabbit-volume" data-rabbit-volume="1" aria-label="分卷导航">"#);
        if self.at > 0 {
            let _ = write!(
                out,
                r#"<a rel="prev" href="{}">← 上一卷</a>"#,
                filename(self.at - 1, Format::Html)
            );
        } else {
            out.push_str("<span></span>");
        }
        let _ = write!(
            out,
            r#"<a href="index.html">总目录 · {} / {}</a>"#,
            self.at + 1,
            self.total
        );
        if self.at + 1 < self.total {
            let _ = write!(
                out,
                r#"<a rel="next" href="{}">下一卷 →</a>"#,
                filename(self.at + 1, Format::Html)
            );
        } else {
            out.push_str("<span></span>");
        }
        out.push_str("</nav>\n");
    }
}
