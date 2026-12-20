//! Scroll and drag input precedes layout. Target resolution must happen
//! afterwards so clicks are evaluated against the newly visible rows.
use super::*;
use std::path::Path;
impl View {
    pub(super) fn scroll_input(&mut self, ui: &Ui, editor: &mut Editor, frame: &Pane<'_>) {
        let Pane {
            hovered,
            pos,
            shift,
            wheel,
            down,
            ..
        } = *frame;
        let Settings {
            accepting, area, ..
        } = frame.settings;
        let ctx = ui.ctx();
        let mut wheel = wheel;
        if hovered
            && !self.source
            && let Some(p) = pos
            && let Some(grid) = self
                .item(p)
                .and_then(|r| r.row.grid.clone())
                .filter(|g| g.paged())
        {
            let dx = ui.input(|i| i.smooth_scroll_delta.x);
            let horizontal = if shift && dx == 0. { wheel } else { dx };
            if horizontal != 0. {
                if shift {
                    wheel = 0.;
                }
                if self.table_wheel.signum() != horizontal.signum() {
                    self.table_wheel = 0.;
                }
                self.table_wheel += horizontal;
                if self.table_wheel.abs() >= 32. {
                    let n = (self.table_wheel / 32.) as isize;
                    self.table_wheel -= n as f32 * 32.;
                    let first = grid
                        .first
                        .saturating_add_signed(-n)
                        .min(grid.columns - grid.spans.len());
                    self.table_offset = Some((grid.at, first));
                    self.follow_cell = false;
                    self.ensure = false;
                    self.invalidate();
                }
            }
        }
        if hovered && wheel != 0. && self.scroll_drag.is_none() {
            self.offset -= wheel.clamp(-area.height() * 2., area.height() * 2.);
            self.invalidate();
            self.ensure = false;
        }
        if self.dragging && !down {
            self.dragging = false;
            if !self.source && accepting && !editor.sel.empty() {
                editor.finish_visual_selection(self.drag_reveal);
            }
            self.invalidate();
        }
        if self.dragging
            && let Some(p) = pos
            && (p.y < area.top() || p.y > area.bottom())
        {
            let delta = (p.y - p.y.clamp(area.top(), area.bottom())).clamp(-40., 40.);
            self.offset += delta;
            self.invalidate();
            ctx.request_repaint_after(Duration::from_millis(12));
        }
    }
    pub(super) fn pointer(
        &mut self,
        ui: &Ui,
        editor: &mut Editor,
        frame: &Pane<'_>,
        reveal: Option<usize>,
        signals: &mut Vec<Signal>,
    ) {
        let Pane {
            now,
            pos,
            hovered,
            down,
            pressed,
            shift,
            ctrl,
            passive,
            ..
        } = *frame;
        let Settings {
            accepting, base, ..
        } = frame.settings;
        let ctx = ui.ctx();
        let response = &frame.response;
        let id = response.id;
        let mut pointer_changed = false;
        let receives_input = accepting && !passive;
        if accepting && let Some(at) = pos {
            let target = self.item(at).and_then(|r| {
                r.row
                    .targets
                    .iter()
                    .find(|t| t.rect.contains((at - r.origin).to_pos2()))
                    .map(|t| (t.action.clone(), t.tip.clone()))
            });
            if hovered {
                let hand = match target.as_ref() {
                    Some((Action::Link(_) | Action::Jump(_), _)) => ctrl,
                    Some(_) => true,
                    None => false,
                };
                ctx.set_cursor_icon(if hand {
                    CursorIcon::PointingHand
                } else {
                    CursorIcon::Text
                });
                if let Some((_, tip)) = &target {
                    response.clone().on_hover_text(tip);
                }
                if receives_input && response.secondary_clicked() {
                    if let Some(byte) = self.hit(at)
                        && !editor.sel.range().contains(&byte)
                    {
                        editor.mov(byte, false);
                        self.caret_changed();
                        pointer_changed = true;
                    }
                    signals.push(Signal::Context(at));
                }
                if receives_input && pressed && self.scroll_drag.is_none() {
                    response.request_focus();
                    self.focused = true;
                    self.ime.clear();
                    let mut click = true;
                    if let Some((action, _)) = target {
                        match action {
                            Action::Columns(at, first) => {
                                self.table_offset = Some((at, first));
                                self.table_wheel = 0.;
                                self.ensure = false;
                                self.follow_cell = false;
                                click = false;
                            }
                            Action::Toggle(p) => {
                                editor.toggle_task(p);
                                click = false;
                            }
                            Action::Language(at) => {
                                if !editor
                                    .syntax
                                    .block(editor.sel.head)
                                    .is_some_and(|b| b.start == at)
                                {
                                    let pos = editor.buf.line_from(at).next;
                                    editor.mov(pos, false);
                                }
                                signals.push(Signal::Language);
                                click = false;
                            }
                            Action::Fold(p) => {
                                editor.toggle_section(p);
                                self.reveal = false;
                                self.ensure = false;
                                click = false;
                            }
                            Action::Copy(range) => {
                                if range.len() < 64 * 1024 * 1024 {
                                    ctx.copy_text(
                                        editor
                                            .buf
                                            .text(range)
                                            .trim_end_matches(['\n', '\r'])
                                            .to_owned(),
                                    );
                                    signals.push(Signal::Notice("已复制代码".into()));
                                }
                                click = false;
                            }
                            Action::Enlarge(key, at) => {
                                signals.push(Signal::Inspect(key, at));
                                click = false;
                            }
                            Action::Media(at, key) if ctrl => {
                                signals.push(Signal::Inspect(key, Some(at)));
                                click = false;
                            }
                            Action::Edit(p) | Action::Media(p, _) => {
                                editor.mov(p, shift);
                                self.caret_changed();
                                click = false;
                            }
                            Action::Contents => {
                                signals.push(Signal::Contents);
                                click = false;
                            }
                            Action::Chapter(p) => {
                                self.navigate(editor, p);
                                click = false;
                            }
                            Action::Jump(p) if ctrl => {
                                self.navigate(editor, p);
                                click = false;
                            }
                            Action::Link(url) if ctrl => {
                                if !url.starts_with('#')
                                    && rabbit_markdown::convert::safe_link(&url)
                                {
                                    ctx.open_url(OpenUrl::new_tab(url));
                                } else if crate::app::files::is_image(Path::new(&url)) {
                                    signals.push(Signal::Inspect(
                                        Arc::new(ArtKey::picture(&url, base)),
                                        None,
                                    ));
                                } else {
                                    signals.push(Signal::Link(url));
                                }
                                click = false;
                            }
                            _ => {}
                        }
                    }
                    if click && let Some(byte) = self.hit(at) {
                        editor.mov(byte, shift);
                        self.drag_reveal = reveal;
                        self.dragging = true;
                        self.caret_changed();
                    }
                    pointer_changed = true;
                }
                if response.triple_clicked()
                    && let Some(byte) = self.hit(at)
                {
                    let l = editor.buf.line_at(byte);
                    editor.select(l.start, l.next);
                    if !self.source {
                        editor.finish_visual_selection(self.drag_reveal);
                    }
                    self.caret_changed();
                    pointer_changed = true;
                } else if response.double_clicked()
                    && let Some(byte) = self.hit(at)
                {
                    editor.select_word(byte);
                    if !self.source {
                        editor.finish_visual_selection(self.drag_reveal);
                    }
                    self.caret_changed();
                    pointer_changed = true;
                }
            }
            if self.dragging
                && down
                && !pressed
                && let Some(byte) = self.hit(at)
                && editor.sel.head != byte
            {
                editor.mov(byte, true);
                self.blink = now;
                pointer_changed = true;
            }
        }
        if pointer_changed {
            self.invalidate();
            ctx.request_repaint();
        }
        if self.focused && receives_input {
            if !response.has_focus() {
                response.request_focus();
            }
            ctx.memory_mut(|m| {
                m.set_focus_lock_filter(
                    id,
                    egui::EventFilter {
                        tab: true,
                        horizontal_arrows: true,
                        vertical_arrows: true,
                        escape: true,
                    },
                )
            });
        }
    }
    pub(super) fn scroll_bar(
        &mut self,
        ui: &Ui,
        editor: &Editor,
        area: Rect,
        t: Palette,
        enabled: bool,
    ) {
        if editor.buf.is_empty() || self.rows.is_empty() {
            return;
        }
        let first = &self.rows[0];
        let last = self.rows.last().unwrap();
        let ratio = |p: &Placed, y: f32| {
            let f = ((y - p.origin.y) / p.row.height.max(1.)).clamp(0., 1.);
            (p.row.start as f64 + ((p.row.next - p.row.start) as f64) * f as f64)
                / editor.buf.len() as f64
        };
        let a = ratio(first, area.top());
        let b = ratio(last, area.bottom());
        if a <= 0. && b >= 1. {
            return;
        }
        let track = bounds(area.right() - 14., area.top() + 3., 14., area.height() - 6.);
        let h = (track.height() * (b - a) as f32).clamp(35., track.height().max(35.));
        let fraction = (a / (1. - (b - a)).max(1e-7)).clamp(0., 1.) as f32;
        let top = track.top() + (track.height() - h) * fraction;
        let rect = bounds(track.left() + 4., top, 6., h);
        let hovered = enabled && ui.rect_contains_pointer(track);
        let (pressed, down, pos) = ui.input(|i| {
            (
                i.pointer.primary_pressed(),
                i.pointer.primary_down(),
                i.pointer.interact_pos(),
            )
        });
        if hovered
            && pressed
            && let Some(p) = pos
        {
            self.scroll_drag = Some(if rect.expand(5.).contains(p) {
                p.y - top
            } else {
                h * 0.5
            });
        }
        if !down {
            self.scroll_drag = None;
        }
        if enabled && let (Some(grab), Some(p)) = (self.scroll_drag, pos) {
            let progress =
                ((p.y - track.top() - grab) / (track.height() - h).max(1.)).clamp(0., 1.);
            let pos = if progress >= 0.999 {
                editor.buf.len()
            } else {
                (editor.buf.len() as f64 * progress as f64 * (1. - (b - a)).max(0.01)) as usize
            };
            self.jump(pos);
            ui.ctx().request_repaint();
        }
        let hot = hovered || self.scroll_drag.is_some();
        ui.painter().rect_filled(
            rect.expand(if hot { 1. } else { 0. }),
            5,
            if hot { t.muted } else { t.border },
        );
    }
}
