//! Template selection, draft editing and modal keyboard actions.
use super::{Gallery, Kind};
use crate::app::{art::ArtCache, theme::*};
use eframe::egui::*;
use egui_phosphor::regular as ph;

pub(super) enum Reply {
    Stay,
    Cancel,
    Insert,
}

impl Gallery {
    fn reset_edit(&mut self) {
        self.serial += 1;
        self.last_input = -10.;
        self.focus = true;
    }
    fn list(&mut self, ui: &mut Ui, t: Palette, area: Rect) {
        let h = ((area.height() - 21.) / self.entries.len() as f32 - 3.)
            .floor()
            .clamp(32., 37.);
        let mut list = ui.new_child(UiBuilder::new().max_rect(area.shrink2(vec2(10., 10.))));
        list.spacing_mut().item_spacing = vec2(0., 3.);
        ScrollArea::vertical()
            .id_salt(("examples", self.kind))
            .auto_shrink([false, false])
            .show(&mut list, |ui| {
                let mut clicked = None;
                for (i, entry) in self.entries.iter().enumerate() {
                    let (rect, resp) =
                        ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::click());
                    if !ui.is_rect_visible(rect) {
                        continue;
                    }
                    let resp = resp
                        .on_hover_cursor(CursorIcon::PointingHand)
                        .on_hover_text(entry.name);
                    let active = i == self.index;
                    let p = ui.painter();
                    if active || resp.hovered() {
                        p.rect_filled(rect, 6, if active { t.selected } else { t.hover });
                    }
                    let color = if active { t.accent } else { t.text };
                    short(
                        p,
                        pos2(rect.left() + 12., rect.center().y),
                        entry.name,
                        if active { bold(14.) } else { font(14.) },
                        color,
                        rect.width() - 32.,
                    );
                    if active {
                        glyph(
                            p,
                            pos2(rect.right() - 14., rect.center().y),
                            ph::CARET_RIGHT,
                            13.,
                            color,
                        );
                    } else if entry.initial != entry.draft {
                        p.circle_filled(pos2(rect.right() - 14., rect.center().y), 2.8, t.marker);
                    }
                    if resp.clicked() {
                        clicked = Some(i);
                    }
                }
                if let Some(i) = clicked {
                    self.index = i;
                    if !self.table && self.entries[i].draft.contains('\n') {
                        self.inline = false;
                    }
                    self.reset_edit();
                }
            });
    }

    fn input(&mut self, ui: &mut Ui, t: Palette, rect: Rect, now: f64) {
        let x = rect.left();
        let y = rect.top() + 15.;
        let p = ui.painter();
        let steps = self.entries[self.index].steps;
        let title = if steps {
            tr!("步骤")
        } else {
            match self.kind {
                Kind::Equation => "LaTeX",
                Kind::Diagram => "Mermaid",
                Kind::OpenUi => "OpenUI",
            }
        };
        label(p, pos2(x, y), title, bold(13.), t.minor);
        let reset_w = text_width(p, tr!("还原"), font(12.5)) + 29.;
        let reset = bounds(rect.right() - reset_w, rect.top(), reset_w, 28.);
        let hit = hover(ui, "template-reset", reset, tr!("恢复当前示例的初始内容"));
        if hit.hovered() {
            p.rect_filled(reset, 6, t.hover);
        }
        glyph(
            p,
            pos2(reset.left() + 11., y),
            ph::ARROW_COUNTER_CLOCKWISE,
            14.,
            t.minor,
        );
        label(
            p,
            pos2(reset.left() + 22., y),
            tr!("还原"),
            font(12.5),
            t.minor,
        );
        if hit.clicked() {
            let entry = &mut self.entries[self.index];
            entry.draft = entry.initial.clone();
            if self.generated == Some(self.index) {
                entry.steps = true;
                self.generated = None;
            }
            self.reset_edit();
        }
        if self.kind == Kind::Diagram && steps {
            let available = reset.left() - x - text_width(p, title, bold(13.)) - 15.;
            let change_w =
                (text_width(p, tr!("编辑 Mermaid 源码"), font(12.5)) + 15.).min(available);
            let change = bounds(reset.left() - change_w - 6., rect.top(), change_w, 28.);
            let hit = hover(
                ui,
                "show-generated",
                change,
                tr!("将当前步骤转成可编辑的 Mermaid 源码"),
            );
            if hit.hovered() {
                p.rect_filled(change, 5, t.selected);
            }
            p.text(
                change.center(),
                Align2::CENTER_CENTER,
                if change_w >= text_width(p, tr!("编辑 Mermaid 源码"), font(12.5)) {
                    tr!("编辑 Mermaid 源码")
                } else {
                    "Mermaid"
                },
                font(12.5),
                t.accent,
            );
            if hit.clicked() {
                let entry = &mut self.entries[self.index];
                entry.draft = entry.source();
                entry.steps = false;
                self.generated = Some(self.index);
                self.reset_edit();
            }
        }
        let wrap = Rect::from_min_max(pos2(x, rect.top() + 33.), rect.max);
        p.rect_filled(wrap, 8, t.side);
        stroke(p, wrap, 8, t.border);
        let r = wrap.shrink2(vec2(12., 8.));
        let mut field = ui.new_child(UiBuilder::new().max_rect(r));
        field.set_clip_rect(r);
        let id = (
            "template-edit",
            self.kind,
            self.tab,
            self.index,
            self.serial,
        );
        ScrollArea::vertical()
            .id_salt(id)
            .auto_shrink([false, false])
            .show(&mut field, |ui| {
                let src = &mut self.entries[self.index].draft;
                let edit = ui.add_sized(
                    vec2(ui.available_width(), r.height()),
                    TextEdit::multiline(src)
                        .id_salt(id)
                        .char_limit(24 * 1024)
                        .frame(Frame::NONE)
                        .font(if steps { font(15.) } else { mono(14.) })
                        .desired_width(f32::INFINITY)
                        .desired_rows(1)
                        .lock_focus(true)
                        .text_color(t.text),
                );
                if self.focus {
                    edit.request_focus();
                    self.focus = false;
                }
                if edit.changed() {
                    self.last_input = now;
                }
            });
    }

    pub(super) fn show(&mut self, ui: &Ui, t: Palette, cache: &mut ArtCache) -> Reply {
        let c = ui.ctx();
        let screen = ui.max_rect();
        let now = c.input(|i| i.time);
        let insert_key = c.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Enter));
        let mut action = Reply::Stay;
        let response = Modal::new(Id::unique("media-templates"))
            .frame(
                Frame::popup(ui.style())
                    .inner_margin(0)
                    .corner_radius(14)
                    .fill(t.panel)
                    .stroke(Stroke::new(1., t.border)),
            )
            .show(c, |ui| {
                let size = (screen.size() - vec2(44., 38.))
                    .min(vec2(838., 604.))
                    .max(vec2(478., 322.));
                let (r, _) = ui.allocate_exact_size(size, Sense::hover());
                let mut inner = ui.new_child(UiBuilder::new().max_rect(r));
                let ui = &mut inner;
                let p = ui.painter().clone();
                let compact = size.y < 476.;
                let narrow = size.x < 665.;
                let header = if compact { 48. } else { 62. };
                let footer = if compact { 52. } else { 65. };
                let side = self
                    .entries
                    .iter()
                    .map(|entry| text_width(&p, entry.name, bold(14.)) + 54.)
                    .fold(if narrow { 134. } else { 172. }, f32::max)
                    .min(size.x * 0.35);
                let pad = if narrow { 13. } else { 21. };
                let middle = r.top() + header / 2.;
                let top = r.top() + header;
                let bottom = r.bottom() - footer;
                let divider = r.left() + side;
                let left = divider + pad;
                let right = r.right() - pad;
                let eq = self.kind == Kind::Equation;
                let title = match (self.kind, self.existing) {
                    (Kind::Equation, false) => tr!("插入公式"),
                    (Kind::Diagram, false) => tr!("插入图表"),
                    (Kind::OpenUi, false) => tr!("插入 OpenUI 界面"),
                    (Kind::Equation, true) => tr!("编辑公式"),
                    (Kind::Diagram, true) => tr!("编辑图表"),
                    (Kind::OpenUi, true) => tr!("编辑 OpenUI 界面"),
                };
                let logo = match self.kind {
                    Kind::Equation => ph::FUNCTION,
                    Kind::Diagram => ph::FLOW_ARROW,
                    Kind::OpenUi => ph::LAYOUT,
                };
                glyph(&p, pos2(r.left() + pad + 10., middle), logo, 22., t.accent);
                label(
                    &p,
                    pos2(r.left() + pad + 31., middle),
                    title,
                    bold(if narrow { 16. } else { 18. }),
                    t.ink,
                );
                if icon_button(
                    ui,
                    t,
                    "close-gallery",
                    bounds(right - 29., middle - 15., 30., 30.),
                    ph::X,
                    tr!("关闭  Esc"),
                    false,
                ) {
                    action = Reply::Cancel;
                }
                if eq {
                    let rail = bounds(right - 201., middle - 16., 153., 32.);
                    p.rect_filled(rail, 7, t.code_bg);
                    for (i, caption) in [tr!("独立"), tr!("行内")].into_iter().enumerate() {
                        let b = bounds(rail.left() + 3. + i as f32 * 74., middle - 13., 73., 26.);
                        let hit = hover(
                            ui,
                            ("placement", i),
                            b,
                            [tr!("独立公式"), tr!("行内公式")][i],
                        );
                        let selected = self.inline == (i == 1);
                        if selected || hit.hovered() {
                            p.rect_filled(b, 5, if selected { t.paper } else { t.hover });
                        }
                        if hit.clicked() {
                            self.inline = i == 1;
                        }
                        p.text(
                            b.center(),
                            Align2::CENTER_CENTER,
                            caption,
                            font(13.),
                            if selected { t.accent } else { t.minor },
                        );
                    }
                }
                p.rect_filled(bounds(r.left(), top, side, bottom - top), 0, t.side);
                p.hline(r.x_range(), top, Stroke::new(1., t.border));
                p.hline(r.x_range(), bottom, Stroke::new(1., t.border));
                p.vline(divider, top..=bottom, Stroke::new(1., t.border));
                self.list(ui, t, bounds(r.left(), top, side, bottom - top));
                let w = right - left;
                let preview_top = top + if compact { 9. } else { 19. };
                let available = bottom - top - 2. * (preview_top - top);
                let preview_height = (available * if eq { 0.4 } else { 0.5 }).round();
                let gap = if compact { 5. } else { 12. };
                let edit = Rect::from_min_max(
                    pos2(left, preview_top + preview_height + gap),
                    pos2(right, bottom - (preview_top - top)),
                );
                self.input(ui, t, edit, now);
                let valid = self.preview(
                    ui,
                    t,
                    bounds(left, preview_top, w, preview_height),
                    cache,
                    now,
                );
                let y = bottom + footer / 2.;
                let text = if self.existing {
                    tr!("更新")
                } else if !self.range.is_empty() {
                    tr!("替换选区")
                } else {
                    tr!("插入")
                };
                let (cancel, active) = dialog_buttons(&p, pos2(right, y), text);
                if button(ui, t, "cancel-media", cancel, tr!("取消"), false, true) {
                    action = Reply::Cancel;
                }
                if button(ui, t, "insert-media", active, text, true, valid) || insert_key && valid {
                    action = Reply::Insert;
                }
                let hint = if self.generated == Some(self.index) {
                    tr!("编辑源码后可点「还原」返回步骤输入。")
                } else {
                    self.entries[self.index].tip
                };
                short(
                    &p,
                    pos2(r.left() + pad, y),
                    hint,
                    font(12.5),
                    t.minor,
                    cancel.left() - r.left() - pad - 10.,
                );
                let note_area = bounds(
                    r.left() + pad,
                    y - 15.,
                    cancel.left() - r.left() - pad - 10.,
                    30.,
                );
                if text_width(&p, hint, font(12.5)) > note_area.width() {
                    ui.interact(
                        note_area,
                        ui.scope_id().with("template-hint"),
                        Sense::hover(),
                    )
                    .on_hover_text(hint);
                }
                ui.interact(active, ui.scope_id().with("submit-hint"), Sense::hover())
                    .on_hover_text(tr!("确认  Ctrl + Enter"));
            });
        if response.should_close() {
            Reply::Cancel
        } else {
            action
        }
    }
}
