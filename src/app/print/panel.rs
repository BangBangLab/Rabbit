use super::*;

fn space(ui: &mut Ui, height: f32) -> Rect {
    ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover())
        .0
}
fn caption(ui: &mut Ui, t: Palette, s: &str) {
    let r = space(ui, 25.);
    label(ui.painter(), r.left_center(), s, bold(13.), t.minor);
}
pub(super) fn segments(ui: &mut Ui, t: Palette, id: &str, items: &[&str], value: usize) -> usize {
    let r = space(ui, 34.);
    let p = ui.painter();
    p.rect_filled(r, 8, t.code_bg);
    let w = (r.width() - 6.) / items.len() as f32;
    let mut selected = value;
    for (i, item) in items.iter().enumerate() {
        let b = bounds(r.left() + 3. + i as f32 * w, r.top() + 3., w, 28.);
        let resp = hover(ui, (id, i), b, "");
        let active = i == value;
        if active || resp.hovered() {
            p.rect_filled(b, 6, if active { t.panel } else { t.hover });
        }
        if active {
            stroke(p, b, 6, t.border);
        }
        p.text(
            b.center(),
            Align2::CENTER_CENTER,
            *item,
            font(13.),
            if active { t.accent } else { t.text },
        );
        if resp.clicked() {
            selected = i;
        }
    }
    selected
}
fn number(ui: &mut Ui, t: Palette, name: &str, unit: &str, n: &mut u8, min: u8, max: u8) {
    let row = space(ui, 40.);
    let w = 116f32
        .min(row.width() - text_width(ui.painter(), name, font(14.)) - 6.)
        .max(94.);
    let box_rect = bounds(row.right() - w, row.center().y - 16., w, 32.);
    short(
        ui.painter(),
        row.left_center(),
        name,
        font(14.),
        t.text,
        row.width() - w - 4.,
    );
    let p = ui.painter();
    stroke(p, box_rect, 7, t.border);
    for (icon, x, dir, tip) in [
        (ph::MINUS, box_rect.left() + 2., -1i8, tr!("减小")),
        (ph::PLUS, box_rect.right() - 28., 1, tr!("增大")),
    ] {
        let rect = bounds(x, box_rect.top() + 3., 26., 26.);
        let resp = hover(ui, (name, dir), rect, tip);
        let next = n.saturating_add_signed(dir).clamp(min, max);
        if resp.hovered() && next != *n {
            p.rect_filled(rect, 5, t.hover);
        }
        glyph(
            p,
            rect.center(),
            icon,
            14.,
            if next == *n { t.muted } else { t.text },
        );
        if resp.clicked() {
            *n = next;
        }
    }
    p.text(
        box_rect.center(),
        Align2::CENTER_CENTER,
        format!("{n} {unit}"),
        font(13.),
        t.ink,
    );
}
fn check(ui: &mut Ui, t: Palette, s: &str, on: &mut bool, tip: &str) {
    let r = space(ui, 35.);
    let resp = hover(ui, s, r, tip);
    if resp.clicked() {
        *on = !*on;
    }
    let p = ui.painter();
    let b = bounds(r.left(), r.center().y - 8., 16., 16.);
    if *on {
        p.rect_filled(b, 4, t.button);
        glyph(p, b.center(), ph::CHECK, 13., Color32::WHITE);
    } else {
        stroke(p, b, 4, if resp.hovered() { t.accent } else { t.muted });
    }
    short(
        p,
        r.left_center() + vec2(26., 0.),
        s,
        font(13.5),
        t.text,
        r.width() - 26.,
    );
}
impl Print {
    fn controls(&mut self, ui: &mut Ui, t: Palette, r: Rect) {
        let pad = if r.width() > 235. { 21. } else { 14. };
        let rect = r.shrink2(vec2(pad, 6.));
        let mut field = ui.new_child(UiBuilder::new().max_rect(rect));
        field.set_clip_rect(rect);
        field.spacing_mut().item_spacing = Vec2::ZERO;
        let old = self.options;
        ScrollArea::vertical()
            .id_salt("paper-controls")
            .auto_shrink([false, false])
            .show(&mut field, |ui| {
                ui.add_space(7.);
                caption(ui, t, tr!("纸张大小"));
                let width = ui.available_width();
                ui.spacing_mut().interact_size.y = 33.;
                let visuals = &mut ui.visuals_mut().widgets;
                visuals.inactive.weak_bg_fill = t.panel;
                visuals.inactive.bg_stroke = Stroke::new(1., t.border);
                visuals.inactive.fg_stroke = Stroke::new(1., t.minor);
                visuals.hovered.weak_bg_fill = t.hover;
                visuals.hovered.bg_stroke = Stroke::new(1., t.marker);
                visuals.active.weak_bg_fill = t.selected;
                let [a, b] = self
                    .options
                    .paper
                    .points()
                    .map(|x| (x * 25.4 / 72.).round() as u16);
                let text = format!("{}    {} × {} mm", self.options.paper.name(), a, b);
                ComboBox::from_id_salt("paper")
                    .width(width)
                    .selected_text(RichText::new(text).font(font(13.)).color(t.ink))
                    .show_ui(ui, |ui| {
                        for paper in Paper::ALL {
                            let [a, b] = paper.points().map(|x| (x * 25.4 / 72.).round() as u16);
                            ui.selectable_value(
                                &mut self.options.paper,
                                paper,
                                format!("{}    {} × {} mm", paper.name(), a, b),
                            );
                        }
                    });
                ui.add_space(12.);
                caption(ui, t, tr!("页面方向"));
                self.options.landscape = segments(
                    ui,
                    t,
                    "orientation",
                    &[tr!("纵向"), tr!("横向")],
                    usize::from(self.options.landscape),
                ) == 1;
                ui.add_space(16.);
                number(ui, t, tr!("页边距"), "mm", &mut self.options.margin_mm, 8, 34);
                number(ui, t, tr!("正文字号"), "pt", &mut self.options.font_pt, 9, 16);
                ui.add_space(9.);
                let d = space(ui, 14.);
                ui.painter()
                    .hline(d.x_range(), d.center().y, Stroke::new(1., t.border));
                check(
                    ui,
                    t,
                    tr!("显示页码"),
                    &mut self.options.numbers,
                    tr!("多页文稿显示页码和总页数"),
                );
                check(
                    ui,
                    t,
                    tr!("页眉显示标题"),
                    &mut self.options.header,
                    tr!("取文档中第一个标题作为页眉"),
                );
                check(
                    ui,
                    t,
                    tr!("一级标题另起一页"),
                    &mut self.options.chapters,
                    tr!("让每章从新的一页开始"),
                );
                check(
                    ui,
                    t,
                    tr!("任务框可勾选"),
                    &mut self.options.interactive_tasks,
                    tr!("在支持表单的阅读器中勾选和保存。关闭后把当前状态固定在页面上，适合印刷与归档。"),
                );
                ui.add_space(12.);
                let row = space(ui, 32.);
                let btn = bounds(row.left(), row.top(), 96., 31.);
                let reset = hover(ui, "reset-page", btn, tr!("恢复默认的 A4 纵向排版"));
                if reset.hovered() {
                    ui.painter().rect_filled(btn, 6, t.hover);
                }
                glyph(
                    ui.painter(),
                    btn.left_center() + vec2(12., 0.),
                    ph::ARROW_COUNTER_CLOCKWISE,
                    15.,
                    t.minor,
                );
                label(
                    ui.painter(),
                    btn.left_center() + vec2(26., 0.),
                    tr!("恢复默认"),
                    font(13.),
                    t.minor,
                );
                if reset.clicked() {
                    self.options = Default::default();
                }
                ui.add_space(8.);
                if let Some(doc) = &self.doc
                    && !doc.notes.is_empty()
                {
                    ui.spacing_mut().item_spacing = vec2(6., 5.);
                    for message in doc.notes.iter().take(6) {
                        ui.label(RichText::new(crate::app::i18n::diagnostic(message)).font(font(12.5)).color(t.minor));
                    }
                }
            });
        if self.options != old {
            self.invalidate(ui.ctx());
        }
    }
    fn preview(&mut self, ui: &mut Ui, t: Palette, area: Rect) {
        let tools = bounds(area.left(), area.top(), area.width(), 46.);
        let canvas = Rect::from_min_max(tools.left_bottom(), area.max);
        let p = &ui.painter().clone();
        p.rect_filled(area, 0, t.side);
        let m = tools.center().y;
        let x = tools.left() + 11.;
        let extra = if self.total >= 1000 { 12. } else { 0. };
        let next = icon_button(
            ui,
            t,
            "next-page",
            bounds(x + 116. + extra, m - 14., 28., 28.),
            ph::CARET_RIGHT,
            tr!("下一页  Page Down"),
            false,
        );
        let prev = icon_button(
            ui,
            t,
            "previous-page",
            bounds(x, m - 14., 28., 28.),
            ph::CARET_LEFT,
            tr!("上一页  Page Up"),
            false,
        );
        let mut number = self.index + 1;
        if self.total > 0 {
            let nr = bounds(x + 29., m - 13., 43., 26.);
            let dv = ui.put(
                nr,
                DragValue::new(&mut number)
                    .speed(0.12)
                    .range(1..=self.total),
            );
            if dv.changed() {
                self.go(number.saturating_sub(1));
            }
            label(
                p,
                pos2(nr.right() + 5., m),
                &format!("/ {}", self.total),
                font(12.5),
                t.minor,
            );
        } else {
            p.text(
                pos2(x + 71., m),
                Align2::CENTER_CENTER,
                "…",
                font(14.),
                t.muted,
            );
        }
        {
            let press = |k| !ui.ctx().egui_wants_keyboard_input() && ui.input(|i| i.key_pressed(k));
            if prev || press(Key::PageUp) || press(Key::ArrowLeft) {
                self.go(self.index.saturating_sub(1));
            }
            if next || press(Key::PageDown) || press(Key::ArrowRight) {
                self.go(self.index + 1);
            }
            if press(Key::Home) {
                self.go(0);
            }
            if press(Key::End) {
                self.go(usize::MAX);
            }
        }
        let right = tools.right() - 12.;
        let mut zoom = 1.;
        if icon_button(
            ui,
            t,
            "shrink-proof",
            bounds(right - 124., m - 14., 28., 28.),
            ph::MINUS,
            tr!("缩小预览"),
            false,
        ) {
            zoom /= 1.25;
        }
        if icon_button(
            ui,
            t,
            "enlarge-proof",
            bounds(right - 64., m - 14., 28., 28.),
            ph::PLUS,
            tr!("放大预览"),
            false,
        ) {
            zoom *= 1.25;
        }
        let mut reset = icon_button(
            ui,
            t,
            "fit-proof",
            bounds(right - 28., m - 14., 28., 28.),
            ph::CORNERS_OUT,
            tr!("适应窗口"),
            false,
        );
        let interaction = ui.interact(
            canvas,
            ui.scope_id().with("paper-image"),
            Sense::click_and_drag(),
        );
        if interaction.hovered() {
            let (wheel, ctrl, factor) =
                ui.input(|i| (i.smooth_scroll_delta.y, i.modifiers.command, i.zoom_delta()));
            zoom *= factor;
            if ctrl {
                zoom *= (wheel * 0.003).exp();
            } else if self.zoom > 1. {
                self.pan.y += wheel;
            } else if wheel.abs() > 0.5 && self.total > 0 {
                if wheel.signum() != self.wheel.signum() {
                    self.wheel = 0.;
                }
                self.wheel += wheel;
                if self.wheel.abs() >= 34. {
                    self.go(self
                        .index
                        .saturating_add_signed(if self.wheel > 0. { -1 } else { 1 }));
                    self.wheel = 0.;
                }
            }
            if interaction.double_clicked() {
                if self.zoom > 1. {
                    reset = true;
                } else {
                    zoom = 2.;
                }
            }
        }
        if reset {
            self.zoom = 1.;
            self.pan = Vec2::ZERO;
        } else if zoom != 1. && zoom.is_finite() {
            let new = (self.zoom * zoom).clamp(1., 5.);
            let pivot = interaction.hover_pos().unwrap_or(canvas.center()) - canvas.center();
            self.pan = pivot + (self.pan - pivot) * (new / self.zoom);
            self.zoom = new;
        }
        if tools.width() > 336. {
            p.text(
                pos2(right - 80., m),
                Align2::CENTER_CENTER,
                format!("{:.0}%", self.zoom * 100.),
                font(12.),
                t.minor,
            );
        }
        if self.total > 0
            && tools.width() > 335. + text_width(p, tr!("滚轮翻页，双击放大"), font(12.))
        {
            p.text(
                tools.center(),
                Align2::CENTER_CENTER,
                tr!("滚轮翻页，双击放大"),
                font(12.),
                t.muted,
            );
        }
        let painter = p.with_clip_rect(canvas);
        let [w, h] = self
            .pages
            .iter()
            .find(|p| p.index == self.index)
            .map_or_else(
                || self.options.dimensions(),
                |p| p.texture.resolution().map(|n| n as f32),
            );
        let fit = ((canvas.height() - 28.) / h)
            .min((canvas.width() - 44.) / w)
            .max(0.02);
        let size = vec2(w, h) * fit * self.zoom;
        let over = ((size - canvas.size()) * 0.5 + vec2(15., 15.)).max(Vec2::ZERO);
        self.pan = (self.pan + interaction.drag_delta()).clamp(-over, over);
        let rect = Rect::from_center_size(canvas.center() + self.pan, size);
        if self.zoom > 1. && interaction.hovered() {
            ui.ctx().set_cursor_icon(if interaction.dragged() {
                CursorIcon::Grabbing
            } else {
                CursorIcon::Grab
            });
        }
        painter.rect_filled(
            rect.expand(3.).translate(vec2(0., 3.)),
            4,
            Color32::from_black_alpha(7),
        );
        painter.rect_filled(rect, 1, Color32::WHITE);
        stroke(&painter, rect.expand(0.5), 1, t.border);
        if let Some(page) = self.pages.iter().find(|p| p.index == self.index) {
            painter.image(
                page.texture.id(),
                rect,
                bounds(0., 0., 1., 1.),
                Color32::WHITE,
            );
        } else if let Some(err) = &self.error {
            let msg = painter.layout(
                err.to_owned(),
                font(13.),
                rgb(0xb1364b),
                (canvas.width() - 46.).max(64.),
            );
            let center = Rect::from_center_size(canvas.center(), msg.size());
            painter.rect_filled(center.expand(7.), 6, rgb(0xffeff0));
            painter.galley(center.min, msg, t.error);
        } else {
            painter.text(
                canvas.center(),
                Align2::CENTER_CENTER,
                if self.doc.is_none() && self.input.is_none() {
                    tr!("正在排版…")
                } else {
                    tr!("正在读入页面…")
                },
                font(13.),
                rgb(0x75788a),
            );
        }
    }

    pub(super) fn show(&mut self, ui: &Ui, t: Palette) -> Action {
        let ctx = ui.ctx();
        self.poll(ctx);
        let screen = ui.max_rect();
        let mut result = Action::Stay;
        let dialog = Modal::new(Id::unique("pdf-proof"))
            .frame(
                Frame::popup(ui.style())
                    .inner_margin(0)
                    .corner_radius(13)
                    .fill(t.panel)
                    .stroke(Stroke::new(1., t.border)),
            )
            .show(ctx, |ui| {
                let size = (screen.size() - vec2(42., 34.))
                    .min(vec2(1160., 920.))
                    .max(vec2(488., 318.));
                let (r, _) = ui.allocate_exact_size(size, Sense::hover());
                let mut child = ui.new_child(UiBuilder::new().max_rect(r));
                let ui = &mut child;
                let p = ui.painter().clone();
                let narrow = size.x < 740.;
                let compact = size.y < 490.;
                let head = if compact { 45. } else { 58. };
                let foot = if compact { 50. } else { 62. };
                let top = r.top() + head;
                let bottom = r.bottom() - foot;
                let m = r.top() + head * 0.5;
                let pad = if narrow { 14. } else { 21. };
                let side = if narrow { 205. } else { 267. };
                let split = r.right() - side;
                glyph(
                    &p,
                    pos2(r.left() + pad + 10., m),
                    ph::FILE_PDF,
                    23.,
                    t.accent,
                );
                let title = if self.input.is_some() {
                    tr!("导入 PDF")
                } else {
                    tr!("导出 PDF")
                };
                let title_x = r.left() + pad + 32.;
                label(&p, pos2(title_x, m), title, bold(17.), t.ink);
                let name_x = title_x + text_width(&p, title, bold(17.)) + 16.;
                short(
                    &p,
                    pos2(name_x, m),
                    &format!("{}   ·   {}", self.name, self.scope),
                    font(13.),
                    t.minor,
                    r.right() - pad - 42. - name_x,
                );
                if icon_button(
                    ui,
                    t,
                    "exit-pdf",
                    bounds(r.right() - pad - 29., m - 15., 30., 30.),
                    ph::X,
                    tr!("关闭  Esc"),
                    false,
                ) {
                    result = Action::Cancel;
                }
                let controls = bounds(split, top, side, bottom - top);
                if let Some(input) = &mut self.input {
                    input.controls(ui, t, controls, self.index);
                } else {
                    self.controls(ui, t, controls);
                }
                self.preview(ui, t, bounds(r.left(), top, split - r.left(), bottom - top));
                p.hline(r.x_range(), top, Stroke::new(1., t.border));
                p.hline(r.x_range(), bottom, Stroke::new(1., t.border));
                p.vline(split, top..=bottom, Stroke::new(1., t.border));
                let y = bottom + foot * 0.5;
                let action = if self.input.is_some() {
                    tr!("导入文稿")
                } else {
                    tr!("保存 PDF")
                };
                let (cancel, save) = dialog_buttons(&p, pos2(r.right() - pad, y), action);
                if button(ui, t, "cancel-pdf", cancel, tr!("取消"), false, true) {
                    result = Action::Cancel;
                }
                let valid = self.doc.is_some()
                    || self
                        .input
                        .as_ref()
                        .is_some_and(|i| self.pending.is_none() && i.count(self.index).is_ok());
                if button(ui, t, "save-pdf", save, action, true, valid)
                    || valid && ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Enter))
                {
                    result = Action::Save;
                }
                let (status, c) = if let Some(input) = &self.input {
                    input.status(self.index, t, self.error.is_some())
                } else if let Some(doc) = &self.doc {
                    let length = model::size(doc.bytes.len());
                    if doc.notes.is_empty() {
                        (msg!("共 {0} 页    ·    {1}", self.total, length), t.minor)
                    } else {
                        (
                            msg!(
                                "{0} 页   ·   {1}   ·   {2} 条提示",
                                self.total,
                                length,
                                doc.notes.len()
                            ),
                            t.error,
                        )
                    }
                } else if self.error.is_some() {
                    (tr!("无法排版").into(), t.error)
                } else {
                    (tr!("正在生成 PDF…").into(), t.muted)
                };
                short(
                    &p,
                    pos2(r.left() + pad, y),
                    &status,
                    font(13.),
                    c,
                    cancel.left() - r.left() - pad - 10.,
                );
            });
        if dialog.should_close() {
            return Action::Cancel;
        }
        if result == Action::Stay {
            self.start(ctx);
        }
        result
    }
}
