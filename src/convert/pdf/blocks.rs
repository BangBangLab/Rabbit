//! Dispatch block layout and keep structural labels with their content.
use super::{BODY, Bookmark, Draw, LIGHT, Layout, PURPLE, Style, graphics::Picture, tasks};
use crate::media;
use krilla::{
    destination::XyzDestination,
    geom::Point,
    tagging::{Tag, TagGroup},
};
use md2star_rs::ast::{self, Block, Inline};

impl Layout<'_> {
    fn heading(&mut self, level: u8, content: &[Inline], attr: &ast::Attr, x: f32, quote: bool) {
        if level == 1 && self.page.options.chapters && self.y > self.page.top {
            self.fit(self.page.height);
        }
        if self.y > self.page.top {
            self.y += if level == 1 { 13. } else { 8. };
        }
        let size = match level {
            1 => 23.,
            2 => 17.,
            3 => 14.,
            _ => 12.,
        };
        self.fit((size * 1.65 + 34.) * self.page.scale);
        let title = ast::plain_text(content);
        if !title.is_empty() {
            self.bookmarks.push(Bookmark {
                level,
                page: self.pages.len(),
                title,
                anchor: attr.id.clone().unwrap_or_default(),
                dest: XyzDestination::new(
                    self.pages.len() - 1,
                    Point::from_xy(0., (self.y - 16.).max(0.)),
                ),
            });
        }
        self.paragraph(
            content,
            x,
            Style {
                face: 1,
                size,
                heading: level,
                color: [28, 33, 55],
                ..Default::default()
            },
            quote,
        );
    }

    fn list(&mut self, items: &[ast::ListItem], start: u64, ordered: bool, x: f32, quote: bool) {
        self.start_list(ordered);
        for (idx, item) in items.iter().enumerate() {
            self.fit(23. * self.page.scale);
            let page = self.pages.len() - 1;
            let before = self.pages[page].len();
            let y = self.y;
            self.start(TagGroup::new(Tag::LI));
            let id = self.start_label(false);
            if let Some(checked) = item.task {
                self.draw(Draw::Task(tasks::Task {
                    id,
                    checked,
                    x: x + 0.5,
                    top: self.y + 2. * self.page.scale,
                    side: 13. * self.page.scale,
                    caption: tasks::caption(&item.content),
                }));
            } else {
                let sign = if ordered {
                    format!("{}.", start + idx as u64)
                } else {
                    "•".into()
                };
                self.draw(Draw::Text(
                    x + 1.,
                    self.y + 12.5 * self.page.scale,
                    sign,
                    Style {
                        color: PURPLE,
                        size: 10.5 * self.page.scale,
                        ..Default::default()
                    },
                ));
            }
            self.close();
            self.start(TagGroup::new(Tag::LBody));
            let body = self.pages[page].len();
            self.blocks(&item.content, x + 21. * self.page.scale, quote);
            // A short paragraph, large formula or figure can be
            // moved as a unit by fit(). Keep its label with it.
            if self.pages.len() > page + 1 && self.pages[page].len() == body {
                let mut prefix = self.pages[page].split_off(before);
                let dy = self.page.top - y;
                for op in &mut prefix {
                    match op {
                        Draw::Task(t) => t.top += dy,
                        Draw::Text(_, baseline, ..) => *baseline += dy,
                        _ => {}
                    }
                }
                self.pages[page + 1].splice(0..0, prefix);
            } else if self.pages.len() == page + 1 && self.y <= y {
                self.y = y + 20. * self.page.scale;
            }
            self.close();
            self.close();
        }
        self.list_depth -= 1;
        self.close();
        self.y += 3.;
    }

    fn footnote(&mut self, label: &str, content: &[Block], x: f32) {
        self.fit(25.);
        self.start(TagGroup::new(Tag::Note));
        self.start_label(true);
        self.draw(Draw::Text(
            x,
            self.y + 12.,
            format!("[{label}]"),
            Style {
                size: 9.,
                color: PURPLE,
                ..Default::default()
            },
        ));
        self.close();
        let width = (label
            .chars()
            .map(|c| {
                self.glyph(
                    c,
                    Style {
                        size: 9.,
                        ..Default::default()
                    },
                )
                .1
            })
            .sum::<f32>()
            + 14.)
            .clamp(22., 130.);
        self.blocks(content, x + width, false);
        self.close();
    }

    pub(super) fn blocks(&mut self, blocks: &[Block], x: f32, quote: bool) {
        let x = x.min(self.page.right - 90.);
        for block in blocks {
            match block {
                Block::Heading {
                    level,
                    content,
                    attr,
                } => {
                    self.heading(*level, content, attr, x, quote);
                }
                Block::Paragraph(content) => self.paragraph(
                    content,
                    x,
                    Style {
                        quote,
                        color: if quote { LIGHT } else { BODY },
                        ..Default::default()
                    },
                    quote,
                ),
                Block::Mermaid { code, .. } => self.figure(Picture::diagram(code), code, x),
                Block::Figure(i) => self.figure(
                    media::picture(&i.src, self.base).map(|a| Picture::raster(a, i.alt_text())),
                    &i.alt_text(),
                    x,
                ),
                Block::CodeBlock {
                    lang: Some(lang),
                    code,
                    ..
                } if matches!(lang.as_str(), "latex" | "math" | "tex" | "katex") => {
                    self.figure(Picture::formula(code, true), code, x)
                }
                Block::CodeBlock {
                    lang: Some(lang),
                    code,
                    ..
                } if ["openui", "openui-lang", "oui"]
                    .iter()
                    .any(|token| lang.eq_ignore_ascii_case(token)) =>
                {
                    self.figure(Picture::openui(code), code, x)
                }
                Block::CodeBlock { code, lang, .. } => {
                    self.code(code, x, lang.as_deref().unwrap_or(""))
                }
                Block::BlockQuote(nested) => self.blocks(nested, x + 14., true),
                Block::Div { content, .. } | Block::Notes(content) => {
                    self.blocks(content, x, quote)
                }
                Block::List {
                    items,
                    start,
                    ordered,
                } => {
                    self.list(items, *start, *ordered, x, quote);
                }
                Block::ThematicBreak => {
                    self.fit(18.);
                    self.draw(Draw::Separator(Some((x, self.y + 6., self.page.right - x))));
                    self.y += 18.;
                }
                Block::Table {
                    headers,
                    rows,
                    caption,
                    aligns,
                    ..
                } => {
                    self.table(headers, rows, aligns, x);
                    self.y += 10.;
                    if !caption.is_empty() {
                        self.paragraph(
                            caption,
                            x,
                            Style {
                                size: 9.5,
                                color: LIGHT,
                                ..Default::default()
                            },
                            false,
                        );
                    }
                }
                Block::FootnoteDef { label, content } => self.footnote(label, content, x),
                Block::RawHtml(s) if s.trim() == crate::syntax::TOC_BLOCK => self.contents_block(x),
                Block::RawHtml(s) if crate::syntax::page_break(s) => {
                    if self.y > self.page.top && self.y <= self.page.bottom + 18. {
                        self.draw(Draw::Separator(None));
                        self.y = self.page.bottom + 20.;
                    }
                }
                Block::RawHtml(s) if crate::html_table::is_table_html(s) => {
                    match crate::html_table::parse(s) {
                        Ok(table) => {
                            self.html_table(&table, x);
                            self.y += 10.;
                        }
                        Err(e) => {
                            self.notes.push(e.to_string());
                            if let Ok(text) = htmd::convert(s)
                                && !text.trim().is_empty()
                            {
                                self.paragraph(&[Inline::Text(text)], x, Style::default(), quote);
                            }
                        }
                    }
                }
                Block::RawHtml(s) => {
                    if let Ok(text) = htmd::convert(s)
                        && !text.trim().is_empty()
                    {
                        self.paragraph(&[Inline::Text(text)], x, Style::default(), quote);
                    }
                }
            }
        }
    }
}
