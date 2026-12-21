//! The two panes share an Editor. The keyboard always goes to the active
//! View, while both sides retain their own virtual rows and scroll offsets.
//! Scroll synchronization uses a visible Markdown byte, never file percent.
use super::*;

pub(super) struct Anchor {
    pub(super) at: usize,
    y: f32,
    fraction: f32,
}
impl Anchor {
    pub(super) fn offset(&self, row: &Row, origin: Pos2) -> f32 {
        if row.start == 0 && self.at == 0 {
            return 0.;
        }
        let local = row
            .nearest(self.at)
            .map(|m| m.at.y + m.text.pos_from_cursor(m.cursor(self.at)).center().y)
            .unwrap_or(self.fraction * row.height);
        origin.y + local - self.y
    }
}

pub(in crate::app) struct Split {
    pub(super) other: View,
    pub(in crate::app) ratio: f32,
    last_area: Option<Rect>,
    last_head: Option<(u64, usize, usize)>,
    following_source: bool,
}
impl Split {
    pub(in crate::app) fn release_rows(&mut self) {
        self.other.release_rows();
    }
    pub(in crate::app) fn invalidate(&mut self) {
        self.other.invalidate();
    }
    pub(in crate::app) fn new(current: &View) -> Self {
        Self {
            other: View {
                source: !current.source,
                anchor: current.anchor,
                focused: false,
                ..Default::default()
            },
            ratio: 0.5,
            last_area: None,
            last_head: None,
            following_source: current.source,
        }
    }
    pub(in crate::app) fn swap(&mut self, current: &mut View, keyboard: bool) {
        current.focused = false;
        current.reveal = false;
        current.quick = None;
        current.tools = None;
        current.dragging = false;
        current.scroll_drag = None;
        current.ime.clear();
        current.ensure = false;
        current.paging = None;
        current.align = None;
        std::mem::swap(current, &mut self.other);
        current.focused = true;
        current.reveal = keyboard;
        current.ensure = keyboard;
        current.blink = -1.;
        self.following_source = current.source;
    }

    fn panes(&mut self, ui: &Ui, area: Rect, accepting: bool, t: Palette) -> [Rect; 2] {
        let min = (260. / area.width()).clamp(0.22, 0.49);
        let middle = |ratio: f32| (area.left() + area.width() * ratio.clamp(min, 1. - min)).round();
        let x = middle(self.ratio);
        let bar = bounds(x - 4., area.top(), 8., area.height());
        let drag = ui.interact(
            bar,
            ui.scope_id().with("split-resize"),
            if accepting {
                Sense::click_and_drag()
            } else {
                Sense::hover()
            },
        );
        if accepting {
            if drag.double_clicked() {
                self.ratio = 0.5;
            } else if drag.dragged()
                && let Some(p) = drag.interact_pointer_pos()
            {
                self.ratio = ((p.x - area.left()) / area.width()).clamp(min, 1. - min);
            }
        }
        let x = middle(self.ratio);
        let active = accepting && (drag.hovered() || drag.dragged());
        let p = ui.painter();
        p.vline(
            x,
            area.y_range(),
            Stroke::new(
                if active { 2. } else { 1. },
                if active { t.accent } else { t.border },
            ),
        );
        p.rect_filled(
            bounds(x - 1.5, area.center().y - 18., 3., 36.),
            2,
            if active { t.accent } else { t.muted },
        );
        drag.on_hover_cursor(CursorIcon::ResizeHorizontal)
            .on_hover_text(tr!("拖动调整分栏宽度，双击均分"));
        [
            Rect::from_min_max(area.min, pos2(x - 4., area.bottom())),
            Rect::from_min_max(pos2(x + 4., area.top()), area.max),
        ]
    }
}

impl View {
    pub(in crate::app) fn keep_visible(&mut self, editor: &Editor) {
        let in_view = self.rows.iter().any(|p| p.row.has(editor.sel.head));
        self.ensure |= self.focused && in_view;
        self.align = None;
        self.invalidate();
    }

    fn align_with(&mut self, from: &View, area: Rect, caret: Option<usize>) {
        let Some(first) = from.rows.first() else {
            return;
        };
        let mark = caret
            .and_then(|at| {
                let visible = from.rows.iter().find(|r| r.row.has(at))?;
                let y = from
                    .caret(at)
                    .map_or(visible.origin.y + visible.row.height * 0.5, |r| {
                        r.center().y
                    });
                (y >= area.top() && y <= area.bottom()).then_some(Anchor {
                    at,
                    y,
                    fraction: 0.5,
                })
            })
            .unwrap_or_else(|| {
                if first.row.start == 0 && from.offset < 1. {
                    return Anchor {
                        at: 0,
                        y: area.top(),
                        fraction: 0.,
                    };
                }
                let y = area.top() + area.height() * 0.28;
                let item = from.item(pos2(area.center().x, y)).unwrap_or(first);
                let relative = (y - item.origin.y).clamp(0., item.row.height);
                let fraction = relative / item.row.height.max(1.);
                let at = if item.row.texts.is_empty() {
                    item.row.start
                        + (item.row.next.saturating_sub(item.row.start + 1) as f32 * fraction)
                            as usize
                } else {
                    item.row.byte(vec2(2., relative))
                };
                let y = from
                    .caret(at)
                    .map_or(item.origin.y + relative, |r| r.center().y);
                Anchor { at, y, fraction }
            });
        self.align = Some(mark);
        self.ensure = false;
    }
    pub(in crate::app) fn show(
        &mut self,
        ui: &Ui,
        editor: &mut Editor,
        media: &mut ArtCache,
        split: Option<&mut Split>,
        cfg: Settings<'_>,
    ) -> Vec<Signal> {
        let Some(split) = split else {
            return self.pane(ui, editor, media, cfg, false).signals;
        };
        let [left, right] = split.panes(ui, cfg.area, cfg.accepting, cfg.theme);
        let pane = |source: bool| if source { left } else { right };
        let (pointer, press, scroll, alt) = ui.input(|i| {
            (
                i.pointer.interact_pos(),
                i.pointer.any_pressed(),
                i.smooth_scroll_delta.y,
                i.modifiers.alt,
            )
        });
        let inside = |r: Rect| {
            cfg.accepting && pointer.is_some_and(|p| r.contains(p)) && ui.rect_contains_pointer(r)
        };
        if press && cfg.accepting && pointer::press_in(ui, pane(!self.source)).is_some() {
            editor.clear_visual_selection();
            split.swap(self, false);
        }
        let active = pane(self.source);
        let secondary = pane(!self.source);
        let signature = (editor.revision, editor.sel.head, editor.sel.anchor);
        let edited = split.last_head != Some(signature);
        let from_other = !edited
            && !self.dragging
            && self.scroll_drag.is_none()
            && inside(secondary)
            && scroll != 0.;
        let reflow = split
            .other
            .key
            .is_some_and(|k| k.body_width != cfg.body_width);
        let sync = !alt && (cfg.accepting || reflow);
        let primary = Settings {
            area: active,
            ..cfg
        };
        let passive = Settings {
            area: secondary,
            slash: false,
            selection_tools: false,
            ..cfg
        };
        let other = &mut split.other;
        let visible_change = |view: &View, area: Rect| {
            view.key.is_none_or(|k| {
                k.rect.height() != area.height()
                    || k.pixels_per_point != ui.ctx().pixels_per_point()
                    || k.art != media.version
                    || k.scale != cfg.zoom
                    || k.body_width != cfg.body_width
            })
        };
        let resized = split.last_area.replace(active) != Some(active);
        let refresh = resized || visible_change(self, active) || visible_change(other, secondary);
        let signals = if from_other {
            let _ = other.pane(ui, editor, media, passive, true);
            if sync {
                self.align_with(other, secondary, None);
                split.following_source = other.source;
            }
            self.pane(ui, editor, media, primary, false).signals
        } else {
            let moving = edited || self.ensure || self.paging.is_some() || resized || reflow;
            let scrolling = self.scrolled || self.dragging || inside(active) && scroll != 0.;
            let PaneOutput {
                signals,
                scrollbar_moved,
            } = self.pane(ui, editor, media, primary, false);
            let scrolling = scrolling || scrollbar_moved;
            if sync && (moving || scrolling || refresh && self.source == split.following_source) {
                let follow_caret = moving && !scrolling && self.focused;
                other.align_with(self, active, follow_caret.then_some(editor.sel.head));
                split.following_source = self.source;
            }
            let _ = other.pane(ui, editor, media, passive, true);
            signals
        };
        split.last_head = Some(signature);
        let p = ui.painter();
        p.hline(
            active.x_range(),
            active.top() + 0.5,
            Stroke::new(1.5, cfg.theme.accent),
        );
        if self.focused
            && editor.sel.empty()
            && cfg.accepting
            && let Some(line) = other.rows.iter().find(|r| r.row.has(editor.sel.head))
        {
            let painter = p.with_clip_rect(secondary);
            let x = if other.source {
                line.origin.x - 13.
            } else {
                line.origin.x - 8.
            };
            let y = line.origin.y;
            painter.rect_filled(
                bounds(x, y + 1., 2.5, (line.row.height - 2.).max(2.)),
                2,
                cfg.theme.marker,
            );
        }
        signals
    }
}
