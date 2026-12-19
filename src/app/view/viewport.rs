//! Virtualized geometry, page motion and caret visibility. The row cache
//! only contains the visible area and is keyed by document and media state.
use super::*;
/// Geometry shared by the speculative page-motion pass and the final layout.
/// Each pass gets a fresh code/grid cache, since it may start on a different row.
struct FrameLayout<'a> {
    settings: Settings<'a>,
    painter: Painter,
    width: f32,
    origin: Pos2,
}

impl<'a> FrameLayout<'a> {
    fn measure(view: &View, ui: &Ui, editor: &Editor, cfg: Settings<'a>) -> Self {
        let Settings {
            area,
            zoom: z,
            wide,
            line_nums,
            ..
        } = cfg;
        let margin = if view.source {
            if line_nums {
                let digits = editor.buf.line_count().unwrap_or(1).max(1).ilog10() as f32 + 1.;
                let base = if area.width() < 465. { 48f32 } else { 78f32 };
                (32. + 7.2 * z * digits).max(base).min(area.width() * 0.4)
            } else {
                24.
            }
        } else {
            ((area.width() - 800.) * 0.5).clamp(24., 60.)
        };
        let width = if view.source {
            area.width() - margin - 29.
        } else {
            (area.width() - margin * 2.).min(if wide {
                1250.
            } else {
                770. * z.clamp(1., 1.14)
            })
        };
        let x = if view.source {
            area.left() + margin
        } else {
            area.center().x - width * 0.5
        };
        let origin = pos2(x, area.top() + if view.source { 14. } else { 24. });
        Self {
            settings: cfg,
            painter: ui.painter().with_clip_rect(area),
            width,
            origin,
        }
    }
    fn engine<'b>(
        &'b self,
        view: &View,
        editor: &'b Editor,
        media: &'b mut ArtCache,
        reveal: Option<usize>,
        follow_cell: bool,
    ) -> Engine<'b> {
        Engine {
            table_offset: view.table_offset,
            follow_cell,
            grid: None,
            code: Default::default(),
            p: &self.painter,
            theme: self.settings.theme,
            zoom: self.settings.zoom,
            width: self.width.max(35.),
            source: view.source,
            reveal,
            base: self.settings.base,
            edit: editor,
            media,
        }
    }
}

impl View {
    fn rebuild(&mut self, engine: &mut Engine<'_>, area: Rect, origin: Pos2) {
        self.rows.clear();
        if let Some(align) = self.align.take() {
            self.anchor = engine.anchor(align.at);
            self.offset = align.offset(&engine.row(self.anchor), origin);
        }
        let mut start = engine.anchor(self.anchor);
        let mut offset = self.offset;
        let mut n = 0;
        while offset < origin.y - area.top() && start > 0 && n < 500 {
            let Some(prev) = engine.previous(start).filter(|&prev| prev < start) else {
                break;
            };
            let r = engine.row(prev);
            offset += r.height;
            start = prev;
            n += 1;
        }
        offset = offset.max(0.);
        let mut y = origin.y - offset;
        for _ in 0..1200 {
            let row = engine.row(start);
            let next = row.next;
            let last = row.last;
            let bottom = y + row.height;
            if bottom > area.top() || last {
                self.rows.push(Placed {
                    row,
                    origin: pos2(origin.x, y),
                });
            }
            y = bottom;
            if last || next <= start || y >= area.bottom() + 4. {
                break;
            }
            start = next;
        }
        if let Some(first) = self.rows.first() {
            self.anchor = first.row.start;
            self.offset = origin.y - first.origin.y;
        }
        // Back-fill the last viewport instead of leaving a page of empty space.
        let pad = (area.height() * 0.14).min(84.);
        if self.rows.last().is_some_and(|p| p.row.last) && y < area.bottom() - pad {
            let needed = area.bottom() - pad - y;
            let mut extra = vec![];
            let mut dy = self.offset;
            let mut prev = self.anchor;
            while dy < needed && prev > 0 && extra.len() < 300 {
                let Some(start) = engine.previous(prev).filter(|&s| s < prev) else {
                    break;
                };
                let r = engine.row(start);
                dy += r.height;
                extra.push(Placed {
                    row: r,
                    origin: pos2(origin.x, origin.y - dy),
                });
                prev = start;
            }
            let shift = needed.min(dy).max(0.);
            for p in self.rows.iter_mut().chain(extra.iter_mut()) {
                p.origin.y += shift;
            }
            if !extra.is_empty() {
                extra.reverse();
                extra.append(&mut self.rows);
                self.rows = extra;
            }
            self.anchor = prev;
            self.offset = (dy - shift).max(0.);
        }
    }

    pub(super) fn arrange(
        &mut self,
        ui: &Ui,
        editor: &mut Editor,
        media: &mut ArtCache,
        cfg: Settings<'_>,
        passive: bool,
    ) -> (Pos2, Option<usize>) {
        let frame = FrameLayout::measure(self, ui, editor, cfg);
        let FrameLayout { width, origin, .. } = frame;
        let Settings {
            area,
            theme: t,
            zoom: z,
            ..
        } = cfg;
        if let Some(motion) = self.paging.take() {
            let goal = self.page_goal(editor, &motion, area, origin, z);
            editor.syntax.prepare_viewport(&editor.buf, self.anchor);
            let reveal = (self.reveal && self.focused).then_some(editor.sel.head);
            let mut engine = frame.engine(self, editor, media, reveal, false);
            self.rebuild(&mut engine, area, origin);
            let target = if motion.down
                && self
                    .rows
                    .last()
                    .is_some_and(|p| p.row.last && p.bottom() <= area.bottom())
            {
                editor.buf.len()
            } else if !motion.down && self.anchor == 0 && self.offset < 1. {
                0
            } else {
                self.hit(goal).unwrap_or(editor.sel.head)
            };
            editor.mov(target, motion.extend);
            self.caret_changed();
            self.x_goal = Some(goal.x);
        }
        let reveal = if passive {
            None
        } else if self.dragging && !self.source {
            self.drag_reveal
        } else {
            editor
                .visual_selection()
                .unwrap_or_else(|| (self.reveal && self.focused).then_some(editor.sel.head))
        };
        let key = LayoutKey {
            rect: Rect::from_min_size(origin, vec2(width, area.height())),
            scale: z,
            source: self.source,
            dark: t.dark,
            reveal,
            revision: editor.revision,
            art: media.version,
            folds: editor.navigation.fold_count(),
        };
        if self.key != Some(key) || self.ensure || self.rows.is_empty() {
            let focus = if self.ensure {
                editor.sel.head
            } else {
                self.anchor
            };
            editor.syntax.prepare_viewport(&editor.buf, focus);
            let mut engine =
                frame.engine(self, editor, media, reveal, self.ensure || self.follow_cell);
            let pos = editor.sel.head;
            if self.ensure && !self.rows.iter().any(|r| r.row.has(pos)) {
                self.anchor = engine.anchor(pos);
                self.offset = -area.height() * 0.34;
            }
            self.rebuild(&mut engine, area, origin);
            if self.ensure {
                if !self.rows.iter().any(|r| r.row.has(pos)) {
                    self.anchor = engine.anchor(pos);
                    self.offset = -area.height() * 0.34;
                    self.rebuild(&mut engine, area, origin);
                }
                if let Some(caret) = self.caret(pos) {
                    let delta = if caret.top() < area.top() + 8. {
                        caret.top() - area.top() - 12.
                    } else if caret.bottom() > area.bottom() - 15. {
                        caret.bottom() - area.bottom() + 28.
                    } else {
                        0.
                    };
                    if delta != 0. {
                        self.offset += delta;
                        self.rebuild(&mut engine, area, origin);
                    }
                }
                self.ensure = false;
            }
            if let Some(grid) = self
                .rows
                .iter()
                .find(|r| r.row.has(pos))
                .and_then(|r| r.row.grid.as_ref())
                .filter(|g| g.paged())
            {
                self.table_offset = Some((grid.at, grid.first));
            }
            self.follow_cell = false;
            self.key = Some(key);
        }

        (origin, reveal)
    }
}
