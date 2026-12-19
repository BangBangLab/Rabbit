//! PDF layout using native fonts, positioned text and embedded graphics. Text
//! remains searchable. A page is emitted from a display list after wrapping.
use crate::media::{self, Artwork, Face};
use anyhow::{Context, Result, anyhow};
use krilla::{
    destination::XyzDestination,
    geom::{Point, Rect},
    image::Image,
    metadata::Metadata,
    outline::{Outline, OutlineNode},
    tagging::{Tag, TagGroup, TagTree},
    text::Font,
};
use md2star_rs::ast::{self, Block, Inline};
use resvg::usvg;
use std::{path::Path, sync::Arc};
use unicode_segmentation::UnicodeSegmentation;
mod backend;
mod contents;
mod preview;
mod settings;
mod structure;
mod table;
mod tasks;
mod wrapping;
pub use super::read_pdf::input::{PdfImport, PdfMode, PdfProgress, PdfSource, PdfStage};
pub use preview::Preview;
use settings::Page;
pub use settings::{Composed, Paper, PdfSettings, compose};
type Ink = [u8; 3];
const BODY: Ink = [40, 45, 63];
const LIGHT: Ink = [107, 112, 134];
const PURPLE: Ink = [90, 72, 194];
const SOFT: Ink = [246, 246, 251];
const MARK: Ink = [255, 239, 172];
const LINE: Ink = [218, 219, 231];
#[derive(Clone, Copy, PartialEq)]
struct Style {
    face: usize,
    size: f32,
    color: Ink,
    strike: bool,
    underline: bool,
    highlight: bool,
    rise: f32,
    italic: bool,
    link: Option<usize>,
    toc: bool,
    code: bool,
    heading: u8,
    quote: bool,
    reference: bool,
    header_cell: bool,
}
impl Default for Style {
    fn default() -> Self {
        Self {
            face: 0,
            size: 11.,
            color: BODY,
            strike: false,
            underline: false,
            highlight: false,
            rise: 0.,
            italic: false,
            link: None,
            toc: false,
            code: false,
            heading: 0,
            quote: false,
            reference: false,
            header_cell: false,
        }
    }
}
type AdvanceSlot = std::cell::Cell<(char, Option<f32>)>;
struct Typeface<'a> {
    metrics: ttf_parser::Face<'a>,
    font: Font,
    widths: Box<[AdvanceSlot]>,
}
impl<'a> Typeface<'a> {
    fn new(data: &'a Arc<Vec<u8>>) -> Result<Self> {
        Ok(Self {
            metrics: ttf_parser::Face::parse(data, 0).map_err(|_| anyhow!("无法读取字体度量"))?,
            font: Font::new(data.clone().into(), 0).context("无法嵌入 PDF 字体")?,
            widths: vec![std::cell::Cell::new(('\0', None)); 2048].into_boxed_slice(),
        })
    }
    fn advance(&self, c: char) -> Option<f32> {
        let slot = &self.widths[(c as usize) % self.widths.len()];
        let (stored, advance) = slot.get();
        if stored == c {
            return advance;
        }
        let advance = self
            .metrics
            .glyph_index(c)
            .and_then(|gid| self.metrics.glyph_hor_advance(gid))
            .map(|w| w as f32 / self.metrics.units_per_em() as f32);
        slot.set((c, advance));
        advance
    }
}
enum Draw {
    Structure(structure::Op),
    Task(tasks::Task),
    Separator(Option<(f32, f32, f32)>),
    Text(f32, f32, String, Style),
    Rect(f32, f32, f32, f32, Ink),
    Image(f32, f32, f32, f32, Graphic),
    Link(Rect, usize),
    ContentsPage(f32, usize),
}
enum Item {
    Text(String, Style),
    Image(Graphic, f32, f32),
}
#[derive(Clone)]
enum Graphic {
    Raster(Image, String),
    Vector(Arc<usvg::Tree>, String, bool),
}
struct Picture {
    graphic: Graphic,
    size: [f32; 2],
    baseline: f32,
}
impl Picture {
    fn raster(art: Artwork, alt: String) -> Self {
        Self {
            graphic: Graphic::Raster(Image::from_rgba8(art.pixels, art.width, art.height), alt),
            size: art.size,
            baseline: art.baseline,
        }
    }
    fn svg(svg: &str, alt: String, baseline: Option<f32>) -> Result<Self> {
        let tree = Arc::new(media::vector(svg)?);
        let size = [tree.size().width(), tree.size().height()];
        Ok(Self {
            graphic: Graphic::Vector(tree, alt, baseline.is_some()),
            size,
            baseline: baseline.unwrap_or(size[1]).clamp(0., size[1]),
        })
    }
    fn formula(tex: &str, display: bool) -> Result<Self> {
        let (svg, baseline) = media::math_svg(tex, display, false)?;
        Self::svg(&svg, media::math_markup(tex, display), Some(baseline))
    }
    fn diagram(s: &str) -> Result<Self> {
        Self::svg(
            &media::mermaid_svg(s, false)?,
            media::diagram_markup(s),
            None,
        )
    }
}
struct Bookmark {
    level: u8,
    page: usize,
    title: String,
    anchor: String,
    dest: XyzDestination,
}
fn outline(nodes: &[Bookmark]) -> Outline {
    fn branch(nodes: &[Bookmark], i: &mut usize) -> OutlineNode {
        let b = &nodes[*i];
        *i += 1;
        let mut node = OutlineNode::new(b.title.clone(), b.dest.clone()).with_open(b.level < 2);
        while nodes.get(*i).is_some_and(|n| n.level > b.level) {
            node.push_child(branch(nodes, i));
        }
        node
    }
    let mut outline = Outline::new();
    let mut i = 0;
    while i < nodes.len() {
        outline.push_child(branch(nodes, &mut i));
    }
    outline
}
struct Run {
    width: f32,
    item: Item,
}
struct Line {
    logical: usize,
    runs: Vec<Run>,
    width: f32,
    ascent: f32,
    descent: f32,
    min_height: f32,
}
impl Line {
    fn new(size: f32) -> Self {
        Self {
            logical: 0,
            runs: vec![],
            width: 0.,
            ascent: size * 0.86,
            descent: size * 0.26,
            min_height: size * 1.55,
        }
    }
    fn height(&self) -> f32 {
        self.min_height.max(self.ascent + self.descent + 4.)
    }
    fn push_text(&mut self, s: &str, style: Style, w: f32) {
        self.width += w;
        self.ascent = self.ascent.max(style.size * 0.86 + style.rise);
        self.descent = self.descent.max(style.size * 0.26 - style.rise);
        if let Some(Run {
            width,
            item: Item::Text(last, st),
        }) = self.runs.last_mut()
            && *st == style
        {
            last.push_str(s);
            *width += w;
        } else {
            self.runs.push(Run {
                width: w,
                item: Item::Text(s.to_string(), style),
            });
        }
    }
}
struct Lines {
    max: f32,
    base_size: f32,
    lines: Vec<Line>,
    wrapping: wrapping::Wrapping,
}
impl Lines {
    fn new(max: f32, size: f32) -> Self {
        Self {
            max,
            base_size: size,
            lines: vec![Line::new(size)],
            wrapping: Default::default(),
        }
    }
    fn line(&mut self) -> &mut Line {
        self.lines.last_mut().unwrap()
    }
    fn newline(&mut self) {
        let mut line = Line::new(self.base_size);
        line.logical = self.line().logical + 1;
        self.lines.push(line);
        self.wrapping = Default::default();
    }
    fn art(&mut self, art: Picture, max_height: f32, factor: f32) {
        let [nw, nh] = art.size;
        let factor = factor.min(self.max / nw).min(max_height / nh);
        let (w, h) = (nw * factor, nh * factor);
        let baseline = (art.baseline * factor).min(h);
        let image = art.graphic;
        self.reserve(w, '\u{fffc}', '\u{fffc}', false, false);
        let line = self.line();
        line.ascent = line.ascent.max(baseline);
        line.descent = line.descent.max(h - baseline);
        line.runs.push(Run {
            width: w,
            item: Item::Image(image, h, baseline),
        });
        line.width += w;
    }
}

struct Layout<'a> {
    page: Page,
    fonts: [Typeface<'a>; 3],
    base: crate::assets::Resolver<'a>,
    notes: &'a mut Vec<String>,
    pages: Vec<Vec<Draw>>,
    y: f32,
    links: Vec<String>,
    bookmarks: Vec<Bookmark>,
    contents: &'a [contents::Entry],
    metadata: Metadata,
    sequence: usize,
    list_depth: usize,
}
impl Layout<'_> {
    fn draw(&mut self, op: Draw) {
        self.pages.last_mut().unwrap().push(op);
    }
    fn fit(&mut self, h: f32) {
        if self.y + h > self.page.bottom
            && self.y > self.page.top
            && !self.pages.last().unwrap().is_empty()
        {
            self.pages.push(vec![]);
            self.y = self.page.top;
        }
    }
    fn glyph(&self, c: char, mut style: Style) -> (Style, f32) {
        let a = self.fonts[style.face]
            .advance(c)
            .or_else(|| {
                style.face = 0;
                self.fonts[0].advance(c)
            })
            .unwrap_or(1.);
        (style, style.size * a)
    }
    fn inlines(&mut self, lines: &mut Lines, inlines: &[Inline], mut st: Style) {
        for el in inlines {
            match el {
                Inline::Text(s) => self.text(lines, s, st),
                Inline::Emph(x) => self.inlines(lines, x, Style { italic: true, ..st }),
                Inline::Strong(x) => self.inlines(
                    lines,
                    x,
                    Style {
                        face: 1,
                        header_cell: false,
                        ..st
                    },
                ),
                Inline::Strikeout(x) => self.inlines(lines, x, Style { strike: true, ..st }),
                Inline::Superscript(x) | Inline::Subscript(x) | Inline::InlineNote(x) => self
                    .inlines(
                        lines,
                        x,
                        Style {
                            size: (st.size * 0.74).max(5.),
                            rise: st.rise
                                + st.size
                                    * if matches!(el, Inline::Subscript(_)) {
                                        -0.21
                                    } else {
                                        0.36
                                    },
                            ..st
                        },
                    ),
                Inline::Code(s) => self.text(
                    lines,
                    s,
                    Style {
                        face: 2,
                        size: st.size * 0.94,
                        code: true,
                        color: PURPLE,
                        ..st
                    },
                ),
                Inline::Link { text, url, .. } => {
                    let link = if super::safe_link(url) {
                        self.links.push(url.strip_prefix('#').map_or_else(
                            || url.clone(),
                            |s| format!("#{}", crate::syntax::decode_fragment(s)),
                        ));
                        Some(self.links.len() - 1)
                    } else {
                        None
                    };
                    self.inlines(
                        lines,
                        text,
                        Style {
                            color: PURPLE,
                            link,
                            ..st
                        },
                    );
                }
                Inline::Math { display, tex } => match Picture::formula(tex, *display) {
                    Ok(a) => lines.art(a, self.page.max_figure_height().min(240.), st.size / 16.),
                    Err(e) => {
                        self.notes.push(e.to_string());
                        self.text(lines, tex, Style { face: 2, ..st });
                    }
                },
                Inline::Image(i) => match media::picture(&i.src, self.base) {
                    Ok(a) => lines.art(
                        Picture::raster(a, i.alt_text()),
                        self.page.max_figure_height().min(300.),
                        0.75,
                    ),
                    Err(e) => {
                        self.notes.push(e.to_string());
                        self.text(lines, &i.alt_text(), st);
                    }
                },
                Inline::Cite(c) => self.text(lines, &ast::cite_text(c), st),
                Inline::FootnoteRef(s) => self.text(
                    lines,
                    &format!("[{s}]"),
                    Style {
                        size: st.size * 0.8,
                        color: PURPLE,
                        reference: true,
                        ..st
                    },
                ),
                Inline::HardBreak => lines.newline(),
                Inline::SoftBreak => self.text(lines, " ", st),
                Inline::RawHtml(s) if s.starts_with("<br") => lines.newline(),
                Inline::RawHtml(s) if s == "<mark>" || s == "</mark>" => {
                    st.highlight = s == "<mark>"
                }
                Inline::RawHtml(s) if s == "<u>" || s == "</u>" => st.underline = s == "<u>",
                Inline::RawHtml(_) => {}
            }
        }
    }
    fn place(&mut self, line: &Line, mut x: f32, top: f32) {
        let base = top + (line.height() - line.ascent - line.descent) * 0.5 + line.ascent;
        for run in &line.runs {
            match &run.item {
                Item::Text(s, style) => {
                    let base = base - style.rise;
                    if style.code || style.highlight {
                        self.draw(Draw::Rect(
                            x,
                            base - style.size,
                            run.width,
                            style.size * 1.32,
                            if style.highlight { MARK } else { SOFT },
                        ));
                    }
                    self.draw(Draw::Text(x, base, s.clone(), *style));
                    if let Some(link) = style.link
                        && let Some(r) =
                            Rect::from_xywh(x, base - style.size, run.width, style.size * 1.3)
                    {
                        self.draw(Draw::Link(r, link));
                        if !style.toc {
                            self.draw(Draw::Rect(x, base + 1.8, run.width, 0.55, style.color));
                        }
                    }
                    if style.strike {
                        self.draw(Draw::Rect(
                            x,
                            base - style.size * 0.33,
                            run.width,
                            0.55,
                            style.color,
                        ));
                    }
                    if style.underline && style.link.is_none() {
                        self.draw(Draw::Rect(x, base + 1.6, run.width, 0.55, style.color));
                    }
                }
                Item::Image(image, h, bl) => {
                    self.draw(Draw::Image(x, base - bl, run.width, *h, image.clone()))
                }
            }
            x += run.width;
        }
    }
    fn paragraph(&mut self, content: &[Inline], x: f32, mut style: Style, quote: bool) {
        style.size *= self.page.scale;
        let mut lines = Lines::new(self.page.right - x, style.size);
        self.inlines(&mut lines, content, style);
        let center = matches!(
            content,
            [Inline::Math { display: true, .. }] | [Inline::Image(_)]
        );
        if lines.lines.len() <= 3 {
            self.fit(lines.lines.iter().map(Line::height).sum());
        }
        let number = self.next_id();
        let mut active = None;
        for line in lines.lines {
            let h = line.height();
            self.fit(h);
            if active != Some(line.logical) {
                if active.is_some() {
                    self.close();
                }
                self.start_paragraph(number, line.logical, style);
                active = Some(line.logical);
            }
            if quote {
                self.draw(Draw::Rect(x - 10., self.y, 2., h, [157, 144, 232]));
            }
            self.place(
                &line,
                if center {
                    x + (self.page.right - x - line.width) * 0.5
                } else {
                    x
                },
                self.y,
            );
            self.y += h;
        }
        if active.is_some() {
            self.close();
        }
        self.y += 5.;
    }
    fn code(&mut self, code: &str, x: f32, language: &str) {
        let size = 9.4 * self.page.scale;
        let mut lines = Lines::new(self.page.right - x - 20., size);
        let snippet = code
            .strip_suffix('\n')
            .unwrap_or(code)
            .replace('\t', "    ");
        let tones = crate::syntax::code::runs(language, &snippet);
        let mut style = Style {
            face: 2,
            size,
            color: [63, 60, 93],
            code: true,
            ..Default::default()
        };
        for (i, line) in snippet.split('\n').enumerate() {
            if i > 0 {
                lines.newline();
            }
            if let Some(row) = tones.get(i) {
                let mut start = 0;
                for &(end, color) in row {
                    style.color = [(color >> 16) as u8, (color >> 8) as u8, color as u8];
                    self.text(&mut lines, &line[start..end], style);
                    start = end;
                }
            } else {
                self.text(&mut lines, line, style);
            }
        }
        self.y += 4.;
        let number = self.next_id();
        let mut active = None;
        for line in lines.lines {
            let h = line.height();
            self.fit(h + 5.);
            if active != Some(line.logical) {
                if active.is_some() {
                    self.close();
                }
                self.start_code(number, line.logical, language);
                active = Some(line.logical);
            }
            self.draw(Draw::Rect(
                x,
                self.y - 3.,
                self.page.right - x,
                h + 6.,
                SOFT,
            ));
            self.place(&line, x + 10., self.y);
            self.y += h;
        }
        if active.is_some() {
            self.close();
        }
        self.y += 11.;
    }
    fn figure(&mut self, result: Result<Picture>, alt: &str, x: f32) {
        match result {
            Ok(img) => {
                let [w, h] = img.size;
                let scale = ((self.page.right - x) / w)
                    .min(self.page.max_figure_height() / h)
                    .min(0.82);
                let (w, h) = (w * scale, h * scale);
                self.fit(h + 16.);
                self.draw(Draw::Image(
                    x + (self.page.right - x - w) * 0.5,
                    self.y + 5.,
                    w,
                    h,
                    img.graphic,
                ));
                self.y += h + 16.;
            }
            Err(e) => {
                self.notes.push(e.to_string());
                self.code(alt, x, "");
            }
        }
    }
    fn blocks(&mut self, blocks: &[Block], x: f32, quote: bool) {
        let x = x.min(self.page.right - 90.);
        for block in blocks {
            match block {
                Block::Heading {
                    level,
                    content,
                    attr,
                } => {
                    if *level == 1 && self.page.options.chapters && self.y > self.page.top {
                        self.fit(self.page.height);
                    }
                    if self.y > self.page.top {
                        self.y += if *level == 1 { 13. } else { 8. };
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
                            level: *level,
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
                            heading: *level,
                            color: [28, 33, 55],
                            ..Default::default()
                        },
                        quote,
                    );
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
                    self.start_list(*ordered);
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
                            let sign = if *ordered {
                                format!("{}.", *start + idx as u64)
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
                Block::FootnoteDef { label, content } => {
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
                Block::RawHtml(s) if s.trim() == crate::syntax::TOC_BLOCK => self.contents_block(x),
                Block::RawHtml(s) if crate::syntax::page_break(s) => {
                    if self.y > self.page.top && self.y <= self.page.bottom + 18. {
                        self.draw(Draw::Separator(None));
                        self.y = self.page.bottom + 20.;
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

pub(super) fn write(
    doc: &ast::Document,
    base: crate::assets::Resolver<'_>,
    notes: &mut Vec<String>,
    options: PdfSettings,
) -> Result<Vec<u8>> {
    let page = options.page()?;
    let regular = media::shared_font(Face::Body).context("未找到可用于 PDF 的字体")?;
    let bold = media::shared_font(Face::Bold).unwrap_or(regular);
    let mono = media::shared_font(Face::Mono).unwrap_or(regular);
    let fonts = [
        Typeface::new(regular)?,
        Typeface::new(bold)?,
        Typeface::new(mono)?,
    ];
    let metadata = Metadata::new()
        .creator("Rabbit Markdown".into())
        .language("zh-CN".into())
        .authors(doc.meta.authors.clone());
    let contents = contents::collect(&doc.blocks);
    let mut layout = Layout {
        page,
        fonts,
        base,
        notes,
        pages: vec![vec![]],
        y: page.top,
        links: vec![],
        bookmarks: vec![],
        contents: &contents,
        metadata,
        sequence: 0,
        list_depth: 0,
    };
    if let Some(title) = &doc.meta.title {
        layout.paragraph(
            &[Inline::Text(title.clone())],
            page.left,
            Style {
                face: 1,
                size: 23.,
                ..Default::default()
            },
            false,
        );
    }
    layout.blocks(&doc.blocks, page.left, false);
    layout.finish()
}
