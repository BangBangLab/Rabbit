//! Virtual scrolling, input, and painting for the native editor.
use super::{
    art::{ArtCache, Key as ArtKey},
    layout::{Action, Engine, Row},
    theme::*,
};
use eframe::egui::{self, *};
use egui_phosphor::regular as ph;
use rabbit_markdown::edit::{Destination, Editor, Format, TableAction};
use std::{ops::Range, sync::Arc, time::Duration};
mod keyboard;
mod paint;
mod pointer;
mod quick;
mod scrollbar;
mod selection;
mod split;
mod viewport;
pub(super) use split::Split;
#[cfg(test)]
mod tests;

struct Placed {
    row: Row,
    origin: Pos2,
}
impl Placed {
    fn bottom(&self) -> f32 {
        self.origin.y + self.row.height
    }
}
#[derive(Clone, Copy, PartialEq)]
struct LayoutKey {
    rect: Rect,
    available: f32,
    body_width: super::width::Width,
    scale: f32,
    pixels_per_point: f32,
    source: bool,
    dark: bool,
    reveal: Option<usize>,
    revision: u64,
    art: u64,
    folds: usize,
}
struct PageMotion {
    down: bool,
    extend: bool,
    screens: u8,
}
pub enum Signal {
    Notice(String),
    Context(Pos2),
    Picture(Arc<ColorImage>),
    Zoom(i8),
    Inspect(Arc<ArtKey>, Option<usize>),
    Link(String),
    Style(Format),
    Language,
    Contents,
}

pub struct View {
    pub source: bool,
    pub focused: bool,
    pub anchor: usize,
    pub(in crate::app) offset: f32,
    rows: Vec<Placed>,
    key: Option<LayoutKey>,
    syntax_window: Option<Range<usize>>,
    scrolled: bool,
    x_goal: Option<f32>,
    ensure: bool,
    dragging: bool,
    drag_reveal: Option<usize>,
    tools: Option<Rect>,
    scroll_drag: Option<scrollbar::Drag>,
    table_offset: Option<(usize, usize)>,
    table_wheel: f32,
    follow_cell: bool,
    paging: Option<PageMotion>,
    blink: f64,
    ime: String,
    hard_end: bool,
    pub reveal: bool,
    quick: Option<quick::Quick>,
    align: Option<split::Anchor>,
}
impl Default for View {
    fn default() -> Self {
        Self {
            source: false,
            focused: true,
            anchor: 0,
            offset: 0.,
            rows: vec![],
            key: None,
            syntax_window: None,
            scrolled: false,
            x_goal: None,
            ensure: false,
            dragging: false,
            drag_reveal: None,
            tools: None,
            scroll_drag: None,
            table_offset: None,
            table_wheel: 0.,
            follow_cell: false,
            paging: None,
            blink: 0.,
            ime: String::new(),
            hard_end: false,
            reveal: false,
            quick: None,
            align: None,
        }
    }
}
#[derive(Clone, Copy)]
pub struct Settings<'a> {
    pub area: Rect,
    pub theme: Palette,
    pub zoom: f32,
    pub base: rabbit_markdown::assets::Resolver<'a>,
    pub matches: &'a [Range<usize>],
    pub accepting: bool,
    pub body_width: super::width::Width,
    pub line_nums: bool,
    pub slash: bool,
    pub selection_tools: bool,
}

/// One immutable sample of the pane's input for this frame.
struct Pane<'a> {
    settings: Settings<'a>,
    response: Response,
    passive: bool,
    hovered: bool,
    now: f64,
    pos: Option<Pos2>,
    down: bool,
    pressed: bool,
    shift: bool,
    ctrl: bool,
    wheel: f32,
    focused: bool,
}
struct PaneOutput {
    signals: Vec<Signal>,
    scrollbar_moved: bool,
}
impl Pane<'_> {
    fn receives_input(&self) -> bool {
        self.settings.accepting && !self.passive
    }
}

impl View {
    pub fn dismiss_quick(&mut self) -> bool {
        self.quick.take().is_some()
    }
    pub(super) fn width_changed(&mut self, at: usize) {
        // An active caret should stay visible during reflow, but a reader
        // who scrolled away from it should stay at the current paragraph.
        if self.focused
            && let Some(key) = self.key
            && self.caret(at).is_some_and(|r| r.intersects(key.rect))
        {
            self.ensure = true;
        }
        self.invalidate();
    }
    pub(super) fn width_ratio(&self) -> Option<u8> {
        let key = self.key?;
        Some(
            (key.rect.width() * 100. / key.available.max(1.))
                .round()
                .clamp(0., 100.) as u8,
        )
    }
    fn scroll_by(&mut self, delta: f32) {
        self.offset += delta;
        self.scrolled = true;
    }
    pub fn invalidate(&mut self) {
        self.key = None;
    }
    // Inactive tabs keep their scroll position but do not pin textures.
    pub(super) fn release_rows(&mut self) {
        self.scroll_drag = None;
        self.rows.clear();
        self.invalidate();
    }
    pub fn jump(&mut self, byte: usize) {
        self.dismiss_quick();
        self.follow_cell = true;
        self.paging = None;
        self.anchor = byte;
        self.offset = if byte == 0 {
            0.
        } else if self.source {
            14.
        } else {
            24.
        };
        self.ensure = false;
        self.invalidate();
    }
    fn destination(&self, editor: &Editor) -> Destination {
        Destination {
            sel: editor.sel,
            top: self.anchor,
            offset: self.offset,
        }
    }
    pub fn remember(&self, editor: &mut Editor) {
        let from = self.destination(editor);
        editor.navigation.remember(from);
    }
    pub fn navigate(&mut self, editor: &mut Editor, at: usize) {
        self.remember(editor);
        editor.mov(at, false);
        self.jump(at);
        self.focused = true;
        self.reveal = false;
        self.x_goal = None;
        self.hard_end = false;
        self.blink = -1.;
    }
    pub fn travel(&mut self, editor: &mut Editor, forward: bool) -> bool {
        let from = self.destination(editor);
        let Some(dest) = editor.navigation.travel(from, forward) else {
            return false;
        };
        editor.select(dest.sel.anchor, dest.sel.head);
        self.jump(dest.top.min(editor.buf.len()));
        self.offset = dest.offset;
        self.focused = true;
        self.reveal = false;
        self.x_goal = None;
        self.hard_end = false;
        self.blink = -1.;
        true
    }
    pub fn outline_position(&self, editor: &Editor) -> usize {
        if self.focused && self.rows.iter().any(|p| p.row.has(editor.sel.head)) {
            return editor.sel.head;
        }
        if let Some(key) = self.key
            && let Some(first) = self.rows.iter().find(|p| p.bottom() > key.rect.top())
        {
            return first.row.start;
        }
        self.anchor
    }
    pub fn caret_changed(&mut self) {
        self.paging = None;
        self.ensure = true;
        self.x_goal = None;
        self.reveal = true;
        self.focused = true;
        self.blink = -1.;
        self.hard_end = false;
    }
    pub fn toggle(&mut self) {
        self.scroll_drag = None;
        self.source = !self.source;
        self.follow_cell = true;
        self.focused = true;
        self.invalidate();
    }
    pub fn go_to(&mut self, editor: &mut Editor, range: Range<usize>) {
        editor.select(range.start, range.end);
        self.caret_changed();
    }
    fn caret(&self, pos: usize) -> Option<Rect> {
        let p = self.rows.iter().find(|p| p.row.has(pos))?;
        let m = p.row.nearest(pos)?;
        let mut cur = m.cursor(pos);
        if self.hard_end {
            cur.prefer_next_row = false;
        }
        Some(
            m.text
                .pos_from_cursor(cur)
                .translate(p.origin.to_vec2() + m.at),
        )
    }
    fn item(&self, p: Pos2) -> Option<&Placed> {
        self.rows
            .iter()
            .find(|row| row.bottom() > p.y && row.row.height > 0.)
            .or_else(|| self.rows.last())
    }
    fn hit(&self, pos: Pos2) -> Option<usize> {
        self.item(pos).map(|r| r.row.byte(pos - r.origin))
    }
    fn vertical(&mut self, editor: &mut Editor, down: bool, extend: bool) {
        let pos = editor.sel.head;
        let x = self
            .x_goal
            .or_else(|| self.caret(pos).map(|x| x.center().x));
        let mut target = None;
        if let Some(index) = self.rows.iter().position(|p| p.row.has(pos)) {
            let p = &self.rows[index];
            if let Some(m) = p.row.nearest(pos) {
                let mut c = m.cursor(pos);
                c.prefer_next_row = !self.hard_end;
                let dx = x.map(|x| x - p.origin.x - m.at.x);
                let (to, found) = if down {
                    m.text.cursor_down_one_row(&c, dx)
                } else {
                    m.text.cursor_up_one_row(&c, dx)
                };
                if found.is_some() {
                    target = Some(m.byte(to));
                }
            }
            if target.is_none() {
                let other = if down {
                    self.rows[index + 1..].iter().find(|r| r.row.height > 1.)
                } else {
                    self.rows[..index].iter().rev().find(|r| r.row.height > 1.)
                };
                if let Some(r) = other {
                    target = Some(r.row.byte(vec2(
                        x.unwrap_or(r.origin.x) - r.origin.x,
                        if down { 0. } else { r.row.height },
                    )));
                }
            }
        }
        let pos = target.unwrap_or_else(|| {
            let line = editor.current();
            let other = if down {
                (!line.is_last()).then(|| editor.buf.line_from(line.next))
            } else {
                editor.buf.previous_line(line.start)
            };
            if let Some(other) = other {
                let n = editor.buf.text(line.start..pos).chars().count();
                other.start
                    + other
                        .text
                        .char_indices()
                        .nth(n)
                        .map_or(other.text.len(), |(i, _)| i)
            } else if down {
                editor.buf.len()
            } else {
                0
            }
        });
        editor.mov(pos, extend);
        self.caret_changed();
        self.x_goal = x;
    }
    fn home_end(&mut self, editor: &mut Editor, end: bool, doc: bool, extend: bool) {
        let pos = editor.sel.head;
        let target = if doc {
            if end { editor.buf.len() } else { 0 }
        } else if let Some(m) = self
            .rows
            .iter()
            .find(|r| r.row.has(pos))
            .and_then(|p| p.row.nearest(pos))
        {
            let mut c = m.cursor(pos);
            c.prefer_next_row = !self.hard_end;
            let goal = m.byte(if end {
                m.text.cursor_end_of_row(&c)
            } else {
                m.text.cursor_begin_of_row(&c)
            });
            if goal == pos {
                let line = editor.current();
                if end { line.end } else { line.start }
            } else {
                goal
            }
        } else if end {
            editor.current().end
        } else {
            editor.current().start
        };
        editor.mov(target, extend);
        self.caret_changed();
        self.hard_end = end;
    }
    fn page(&mut self, down: bool, extend: bool) {
        // Index completion and asset refresh can invalidate the previous
        // layout before key delivery. Defer geometry to this frame's viewport.
        let screens = self
            .paging
            .as_ref()
            .filter(|p| p.down == down && p.extend == extend)
            .map_or(1, |p| p.screens.saturating_add(1).min(32));
        self.paging = Some(PageMotion {
            down,
            extend,
            screens,
        });
        self.ensure = false;
        self.invalidate();
    }

    fn page_goal(
        &mut self,
        editor: &Editor,
        motion: &PageMotion,
        area: Rect,
        origin: Pos2,
        zoom: f32,
    ) -> Pos2 {
        let caret = self.caret(editor.sel.head);
        let line = caret.map_or(24. * zoom, |r| r.height()).max(1.);
        let x = self
            .x_goal
            .or_else(|| caret.map(|r| r.center().x))
            .unwrap_or(origin.x);
        let y = caret
            .map(|r| r.center().y)
            .filter(|&y| area.y_range().contains(y))
            .unwrap_or(area.center().y);
        // Keep at least one line for reading context. A single long paragraph
        // can span many screens even when the file has no physical newlines.
        let step = ((area.height() / line).floor() - 1.).max(1.) * line * f32::from(motion.screens);
        self.offset += if motion.down { step } else { -step };
        pos2(x, y)
    }

    fn begin_pane<'a>(
        &mut self,
        ui: &Ui,
        editor: &mut Editor,
        settings: Settings<'a>,
        passive: bool,
    ) -> Pane<'a> {
        let Settings {
            area,
            accepting,
            selection_tools,
            slash,
            ..
        } = settings;
        let (now, pos, down, pressed, shift, ctrl, wheel, focused) = ui.input(|i| {
            (
                i.time,
                i.pointer.interact_pos(),
                i.pointer.primary_down(),
                i.pointer.primary_pressed(),
                i.modifiers.shift,
                i.modifiers.command,
                i.smooth_scroll_delta.y,
                i.focused,
            )
        });
        if self.blink < 0. {
            self.blink = now;
        }
        let draw_area = Rect::from_min_max(area.min, area.max - vec2(scrollbar::WIDTH, 0.));
        let id = ui.scope_id().with(("rabbit-editor", self.source));
        let response = ui.interact(draw_area, id, Sense::click_and_drag());
        if self.source && !passive {
            editor.clear_visual_selection();
        }
        let over_tools = self.tools.take().is_some_and(|r| {
            selection_tools
                && editor.visual_selection().is_some()
                && pos.is_some_and(|p| r.contains(p))
        });
        let over_picker = self
            .quick
            .as_ref()
            .is_some_and(|q| pos.is_some_and(|p| q.rect.contains(p)));
        if let Some(picker) = &self.quick
            && ((!picker.is_math() && (!slash || self.source))
                || !accepting
                || !self.focused
                || !focused
                || pressed && !over_picker)
        {
            self.quick = None;
        }
        let hovered =
            accepting && !over_picker && !over_tools && ui.rect_contains_pointer(draw_area);

        Pane {
            settings,
            response,
            passive,
            hovered,
            now,
            pos,
            down,
            pressed,
            shift,
            ctrl,
            wheel,
            focused,
        }
    }

    fn pane(
        &mut self,
        ui: &Ui,
        editor: &mut Editor,
        media: &mut ArtCache,
        cfg: Settings<'_>,
        passive: bool,
    ) -> PaneOutput {
        let mut signals = vec![];
        let mut frame = self.begin_pane(ui, editor, cfg, passive);
        let scroll_target = self.scrollbar_input(ui, editor, &frame);
        if self.scroll_drag.is_some() || scroll_target.is_some() {
            frame.hovered = false;
        }
        if let Some(byte) = scroll_target {
            self.jump(byte as usize);
            // The outline and status bar were drawn before the editor.
            ui.ctx().request_repaint();
        }
        self.scroll_input(ui, editor, &frame);
        let (origin, reveal) = self.arrange(ui, editor, media, &frame, scroll_target);
        self.pointer(ui, editor, &frame, reveal, &mut signals);
        self.paint(ui, editor, &frame, origin);
        if !self.source && media.remote.tracking() {
            for placed in &self.rows {
                for target in &placed.row.targets {
                    if let Action::Media(_, key) | Action::Enlarge(key, _) = &target.action
                        && let ArtKey::Remote(url) = key.as_ref()
                        && cfg
                            .area
                            .intersects(target.rect.translate(placed.origin.to_vec2()))
                    {
                        media.remote.observe(url, false);
                    }
                }
            }
        }

        let Settings {
            area,
            theme: t,
            selection_tools,
            ..
        } = cfg;
        let focused = frame.focused;
        let receives_input = frame.receives_input();
        let draw_area = frame.response.rect;
        let ctx = ui.ctx();
        self.paint_scrollbar(ui, editor, cfg);
        if selection_tools
            && self.focused
            && focused
            && receives_input
            && !self.source
            && self.ime.is_empty()
            && self.quick.is_none()
            && !self.dragging
            && self.scroll_drag.is_none()
            && editor.visual_selection().is_some()
            && let Some(format) = self.selection_tools(ui, editor, draw_area, t)
        {
            signals.push(Signal::Style(format));
        }
        if self.ime.is_empty()
            && let Some(mut picker) = self.quick.take()
            && let Some(caret) = self.caret(editor.sel.head)
            && area.intersects(caret)
            && picker.sync(editor)
        {
            if picker.show(ui, t, area, caret, media) {
                picker.insert(editor);
                self.caret_changed();
                ctx.request_repaint();
            } else {
                self.quick = Some(picker);
            }
        }
        PaneOutput {
            signals,
            scrollbar_moved: scroll_target.is_some(),
        }
    }
}
