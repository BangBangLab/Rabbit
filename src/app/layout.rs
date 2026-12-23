//! Laid-out rows own a map from glyph positions to original Markdown bytes.
//! Keeping that map local to the viewport makes collapsed syntax, links and
//! formula images participate in the same selection and undo model as text.
use super::{
    art::{ArtCache, Key as ArtKey, Status, Texture},
    theme::*,
};
use eframe::egui::{
    text::{CCursor, CharIndex, LayoutJob, TextFormat},
    *,
};
use egui_phosphor::regular as ph;
use rabbit_markdown::{
    buffer::Line,
    edit::{Alignment, Editor},
    syntax::{self, BlockKind, Prefix, Style as MarkStyle, code},
};
use std::{ops::Range, sync::Arc};
mod contents;
mod figure;
mod grid;
mod html_table;
mod paragraph;
mod plain;
mod rich;
mod table;
use grid::Grid;
use plain::CodeContext;

#[derive(Clone)]
pub enum Action {
    Toggle(usize),
    Fold(usize),
    FoldCode(usize),
    Edit(usize),
    Media(usize, Arc<ArtKey>),
    Enlarge(Arc<ArtKey>, Option<usize>),
    Link(String),
    Jump(usize),
    Chapter(usize),
    Contents,
    Columns(usize, usize),
    Copy(Range<usize>),
    Language(usize),
}
pub struct Target {
    pub rect: Rect,
    pub action: Action,
    pub tip: String,
}
pub struct Mapped {
    pub at: Vec2,
    pub text: Arc<Galley>,
    stops: Vec<usize>,
    pub span: Range<usize>,
}
impl Mapped {
    pub fn cursor(&self, byte: usize) -> CCursor {
        let idx = self.stops.partition_point(|&p| p <= byte).saturating_sub(1);
        CCursor {
            index: CharIndex(idx),
            prefer_next_row: true,
        }
    }
    pub fn byte(&self, cursor: CCursor) -> usize {
        self.stops
            .get(cursor.index.0)
            .copied()
            .unwrap_or(self.span.end)
    }
    pub fn hit(&self, p: Vec2) -> usize {
        self.byte(self.text.cursor_from_pos(p - self.at))
    }
    pub fn spans(&self, selection: Range<usize>, mut draw: impl FnMut(Rect)) {
        if selection.is_empty()
            || selection.start > self.span.end
            || selection.end <= self.span.start
        {
            return;
        }
        let start = self.cursor(selection.start).index.0;
        let end = self.cursor(selection.end).index.0;
        let beyond = selection.end > self.span.end;
        let mut i = 0;
        for (n, row) in self.text.rows.iter().enumerate() {
            let j = i + row.char_count_excluding_newline().0;
            if start <= j && end >= i {
                let left = row.x_offset(CharIndex(start.saturating_sub(i)));
                let right = row.x_offset(CharIndex(end.min(j) - i))
                    + if beyond && n + 1 == self.text.rows.len() {
                        4.
                    } else {
                        0.
                    };
                if right > left {
                    draw(bounds(
                        self.at.x + row.pos.x + left,
                        self.at.y + row.pos.y,
                        right - left,
                        row.height(),
                    ));
                }
            }
            i += row.char_count_including_newline().0;
        }
    }
}
pub enum Paint {
    Fill(Rect, u8, Color32),
    Border(Rect, u8, Color32),
    Label(Pos2, Align2, String, FontId, Color32),
    Short(Pos2, String, FontId, Color32, f32),
    Icon(Pos2, &'static str, f32, Color32),
    Image(Rect, Texture),
    Galley(Pos2, Arc<Galley>, Color32),
    Dot(Pos2, f32, Color32),
}
pub struct Row {
    pub start: usize,
    pub end: usize,
    pub next: usize,
    pub last: bool,
    pub height: f32,
    width: f32,
    pub texts: Vec<Mapped>,
    pub targets: Vec<Target>,
    pub paint: Vec<Paint>,
    pub(super) grid: Option<Arc<Grid>>,
}
impl Row {
    fn new(l: &Line, width: f32) -> Self {
        Self {
            start: l.start,
            end: l.end,
            next: l.next,
            last: l.is_last(),
            height: 0.,
            width,
            texts: vec![],
            targets: vec![],
            paint: vec![],
            grid: None,
        }
    }
    pub fn has(&self, pos: usize) -> bool {
        pos >= self.start && (pos < self.next || self.last && pos == self.next)
    }
    pub fn nearest(&self, pos: usize) -> Option<&Mapped> {
        if let Some(grid) = &self.grid
            && grid.paged()
            && (grid.first > 0 && self.texts.first().is_some_and(|s| pos < s.span.start)
                || grid.first + grid.spans.len() < grid.columns
                    && self.texts.last().is_some_and(|s| pos > s.span.end))
        {
            return None;
        }
        self.texts
            .iter()
            .min_by_key(|x| x.span.start.saturating_sub(pos) + pos.saturating_sub(x.span.end))
    }
    pub fn byte(&self, p: Vec2) -> usize {
        if let Some(grid) = &self.grid
            && !self.texts.is_empty()
        {
            let col = grid
                .spans
                .partition_point(|&(_, right, _)| right <= p.x)
                .min(self.texts.len() - 1);
            let m = &self.texts[col];
            let y = (p.y - m.at.y).clamp(0., (m.text.size().y - 0.1).max(0.));
            return m.hit(vec2(p.x, m.at.y + y)).min(self.end);
        }
        let Some(mapped) = self.texts.iter().min_by(|a, b| {
            let dist = |m: &Mapped| {
                Rect::from_min_size(m.at.to_pos2(), m.text.size()).distance_to_pos(p.to_pos2())
            };
            dist(a).total_cmp(&dist(b))
        }) else {
            return self
                .targets
                .iter()
                .find_map(|t| {
                    if let Action::Edit(p) | Action::Media(p, _) = t.action {
                        Some(p)
                    } else {
                        None
                    }
                })
                .unwrap_or(self.start);
        };
        let y = (p.y - mapped.at.y).clamp(0., (mapped.text.size().y - 0.1).max(0.));
        mapped.hit(vec2(p.x, mapped.at.y + y)).min(self.end)
    }
    fn label(&mut self, x: f32, y: f32, s: impl Into<String>, f: FontId, c: Color32) {
        self.paint.push(Paint::Label(
            pos2(x, y),
            Align2::LEFT_CENTER,
            s.into(),
            f,
            c,
        ));
    }
    fn target(&mut self, rect: Rect, action: Action, tip: impl Into<String>) {
        self.targets.push(Target {
            rect,
            action,
            tip: tip.into(),
        });
    }
    fn background(&mut self, rect: Rect, r: u8, c: Color32) {
        self.paint.insert(0, Paint::Fill(rect, r, c));
    }
    pub fn draw(
        &self,
        p: &Painter,
        origin: Pos2,
        theme: Palette,
        selected: Range<usize>,
        results: &[Range<usize>],
    ) {
        let off = origin.to_vec2();
        for op in &self.paint {
            match op {
                Paint::Fill(rect, r, c) => {
                    p.rect_filled(rect.translate(off), *r, *c);
                }
                Paint::Border(rect, r, c) => stroke(p, rect.translate(off), *r, *c),
                Paint::Label(pos, align, s, f, c) => {
                    p.text(*pos + off, *align, s, f.clone(), *c);
                }
                Paint::Short(pos, s, f, c, width) => short(p, *pos + off, s, f.clone(), *c, *width),
                Paint::Icon(center, ic, size, c) => glyph(p, *center + off, ic, *size, *c),
                Paint::Image(r, t) => {
                    p.image(
                        t.handle.id(),
                        r.translate(off),
                        bounds(0., 0., 1., 1.),
                        Color32::WHITE,
                    );
                }
                Paint::Galley(pos, galley, color) => {
                    p.galley(*pos + off, galley.clone(), *color);
                }
                Paint::Dot(pos, rad, c) => {
                    p.circle_filled(*pos + off, *rad, *c);
                }
            }
        }
        for m in &self.texts {
            p.galley(origin + m.at, m.text.clone(), theme.text);
            let i = results.partition_point(|r| r.end <= m.span.start);
            for range in results[i..].iter().take_while(|r| r.start <= m.span.end) {
                m.spans(range.clone(), |r| {
                    p.rect_filled(r.translate(off), 2, theme.found);
                });
            }
            m.spans(selected.clone(), |r| {
                p.rect_filled(r.translate(off), 1, theme.selection);
            });
        }
        if self.texts.is_empty() && self.height > 0. {
            // A caret in the source pane also lies inside the preview's
            // collapsed block. It should only produce a gutter marker.
            let overlaps = |range: &Range<usize>| {
                !range.is_empty() && range.start < self.next && range.end > self.start
            };
            let fill = if overlaps(&selected) {
                theme.selection
            } else {
                let i = results.partition_point(|r| r.end <= self.start);
                if !results[i..]
                    .iter()
                    .take_while(|r| r.start < self.next)
                    .any(overlaps)
                {
                    return;
                }
                theme.found
            };
            let column = bounds(0., 0., self.width, self.height);
            let rect = if self
                .targets
                .iter()
                .any(|t| matches!(t.action, Action::Edit(_)))
            {
                column
            } else {
                self.targets
                    .iter()
                    .find(|t| matches!(t.action, Action::Media(..)))
                    .map_or(column, |t| column.intersect(t.rect))
            };
            p.rect_filled(rect.translate(off), 4, fill);
        }
    }
}

pub struct Engine<'a> {
    pub p: &'a Painter,
    pub theme: Palette,
    pub zoom: f32,
    pub width: f32,
    pub source: bool,
    pub reveal: Option<usize>,
    pub base: rabbit_markdown::assets::Resolver<'a>,
    pub edit: &'a Editor,
    pub media: &'a mut ArtCache,
    pub(super) table_offset: Option<(usize, usize)>,
    pub(super) follow_cell: bool,
    pub(super) grid: Option<Arc<Grid>>,
    pub(super) code: CodeContext,
}
impl Engine<'_> {
    fn active(&self, start: usize, end: usize) -> bool {
        self.reveal.is_some_and(|pos| pos >= start && pos <= end)
    }
    fn collapsed(&self, b: &syntax::Block) -> bool {
        let limit = if matches!(b.kind, BlockKind::HtmlTable) {
            128 * 1024
        } else {
            96 * 1024
        };
        !self.source
            && b.closed
            && matches!(
                b.kind,
                BlockKind::Math | BlockKind::Mermaid | BlockKind::OpenUi | BlockKind::HtmlTable
            )
            && b.body.len() <= limit
            && !self.active(
                b.start,
                b.next.saturating_sub(usize::from(
                    self.edit.buf.byte(b.next.saturating_sub(1)) == Some(b'\n'),
                )),
            )
    }
    pub fn anchor(&self, byte: usize) -> usize {
        let pos = self.edit.buf.line_start(byte);
        if !self.source
            && let Some(fold) = self
                .edit
                .navigation
                .folded(pos.min(self.edit.buf.len().saturating_sub(1)))
        {
            return fold.start;
        }
        if let Some(b) = self.edit.syntax.block(pos)
            && (self.collapsed(b) || !self.source && self.edit.navigation.code_folded(b))
        {
            b.start
        } else {
            pos
        }
    }
    pub fn previous(&self, start: usize) -> Option<usize> {
        (start > 0).then(|| self.anchor(start - 1))
    }

    pub fn row(&mut self, start: usize) -> Row {
        let l = self.edit.buf.line_from(start);
        let mut row = Row::new(&l, self.width);
        let b = self.edit.syntax.block(l.start);
        if self.source {
            self.raw(&l, &mut row, true, b);
        } else if let Some(b) = b {
            if self.collapsed(b) {
                if matches!(b.kind, BlockKind::HtmlTable) {
                    self.html_table_block(&mut row, b);
                } else {
                    self.figure(&mut row, b);
                }
            } else if matches!(b.kind, BlockKind::Table) {
                self.table(&l, &mut row, b);
            } else if let BlockKind::Setext(level) = b.kind {
                if l.start == b.start {
                    self.paragraph(&l, &mut row, Some(level));
                } else if self.active(l.start, l.end) {
                    self.raw(&l, &mut row, true, None);
                } else {
                    row.height = 0.5;
                }
            } else {
                self.code(&l, &mut row, b);
            }
        } else {
            self.paragraph(&l, &mut row, None);
        }
        if !self.source
            && let Some(section) = self.edit.section(start)
            && section.start == start
            && section.body < section.end
        {
            let folded = self.edit.navigation.folded(start).is_some();
            let mid = row.texts.first().map_or(row.height * 0.5, |m| {
                m.at.y + m.text.rows.first().map_or(12., |r| r.height() * 0.5)
            });
            let rect = bounds(-25., mid - 12., 23., 24.);
            row.target(
                rect,
                Action::Fold(start),
                if folded {
                    tr!("展开章节")
                } else {
                    tr!("折叠章节")
                },
            );
            if folded {
                let y = row.height;
                row.height += 19.;
                let chip = bounds(1., y - 1., 35., 17.);
                row.paint.push(Paint::Fill(chip, 5, self.theme.selected));
                row.paint.push(Paint::Icon(
                    chip.center(),
                    ph::DOTS_THREE,
                    16.,
                    self.theme.accent,
                ));
                row.target(chip.expand(2.), Action::Fold(start), tr!("展开章节"));
                row.next = section.end;
                row.last = row.next == self.edit.buf.len();
            }
        }
        if row.last {
            row.height = row.height.max(4.);
        }
        row
    }
}
struct TextSpec<'a> {
    content: &'a str,
    offset: usize,
    pos: Vec2,
    width: f32,
    format: TextFormat,
    marks: &'a [syntax::Mark],
    table_cell: bool,
}
