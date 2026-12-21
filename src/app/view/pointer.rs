//! Scroll and drag input precedes layout. Target resolution must happen
//! afterwards so clicks are evaluated against the newly visible rows.
use super::*;
use std::path::Path;

// A full drag may arrive between two frames. egui clears press_origin on
// release, and interact_pos may already refer to a later hover or another pane.
pub(super) fn primary_button_pos(input: &InputState, pressed: bool) -> Option<Pos2> {
    input.raw.events.iter().rev().find_map(|event| match event {
        Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed: state,
            ..
        } if *state == pressed => Some(*pos),
        _ => None,
    })
}

/// Use the same hit test when activating a pane and picking up its scrollbar.
pub(super) fn press_in(ui: &Ui, area: Rect) -> Option<Pos2> {
    let pos = ui.input(|i| {
        if i.pointer.primary_pressed() {
            primary_button_pos(i, true)
        } else {
            i.pointer
                .press_origin()
                .or_else(|| i.pointer.interact_pos())
        }
    })?;
    (area.intersect(ui.clip_rect()).contains(pos)
        && ui.ctx().layer_id_at(pos) == Some(ui.layer_id()))
    .then_some(pos)
}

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
            self.scroll_by(-wheel.clamp(-area.height() * 2., area.height() * 2.));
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
            self.scroll_by(delta);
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
                let folding = matches!(&target, Some((Action::FoldCode(_) | Action::Fold(_), _)));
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
                            Action::FoldCode(start) => {
                                editor.toggle_code_fold(start);
                                self.reveal = false;
                                self.ensure = false;
                                self.invalidate();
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
                                    signals.push(Signal::Notice(tr!("已复制代码").into()));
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
                if !folding
                    && response.triple_clicked()
                    && let Some(byte) = self.hit(at)
                {
                    let l = editor.buf.line_at(byte);
                    editor.select(l.start, l.next);
                    if !self.source {
                        editor.finish_visual_selection(self.drag_reveal);
                    }
                    self.caret_changed();
                    pointer_changed = true;
                } else if !folding
                    && response.double_clicked()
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
}
