//! PDF layout using native fonts, positioned text and embedded graphics. Text
//! remains searchable. A page is emitted from a display list after wrapping.
use anyhow::Result;
use fonts::Typeface;
use graphics::Graphic;
use krilla::{
    destination::XyzDestination,
    geom::Rect,
    metadata::Metadata,
    outline::{Outline, OutlineNode},
    tagging::{Tag, TagGroup, TagTree},
};
use md2star_rs::ast::{self, Block, Inline};
mod backend;
mod blocks;
mod contents;
mod fonts;
mod graphics;
mod inline;
mod paragraph;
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
}

pub(super) fn write(
    doc: &ast::Document,
    base: crate::assets::Resolver<'_>,
    notes: &mut Vec<String>,
    options: PdfSettings,
) -> Result<Vec<u8>> {
    let page = options.page()?;
    let fonts = fonts::load()?;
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
