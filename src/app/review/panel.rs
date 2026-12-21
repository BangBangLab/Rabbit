//! Modal layout, keyboard bindings and the virtualized change list.
use super::{
    Panel, Review,
    detail::{decision, short_line},
};
use crate::app::{model, theme::*};
use eframe::egui::*;
use egui_phosphor::regular as ph;
use rabbit_markdown::merge::Choice;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Action {
    Stay,
    Apply,
    Cancel,
}

impl Review {
    fn keyboard(&mut self, ctx: &Context) {
        if self.choices.is_empty() || self.confirm_cancel {
            return;
        }
        if ctx.input(|i| i.key_pressed(Key::F7)) {
            self.step(ctx.input(|i| i.modifiers.shift));
        }
        let number = ctx.input(|i| {
            i.modifiers
                .alt
                .then(|| {
                    [Key::Num1, Key::Num2, Key::Num3, Key::Num4]
                        .iter()
                        .position(|key| i.key_pressed(*key))
                })
                .flatten()
        });
        match number {
            Some(0) => self.select_choice(Choice::Local),
            Some(1) => self.select_choice(Choice::Disk),
            Some(2) => self.select_choice(Choice::Both),
            Some(3) => self.edit(),
            _ => (),
        }
    }
    fn list(&mut self, ui: &mut Ui, height: f32, t: Palette) {
        let count = self.choices.len();
        let row = 56.;
        let mut scroll = ScrollArea::vertical()
            .id_salt("changes")
            .max_height(height)
            .auto_shrink([false, false]);
        let gap = ui.spacing().item_spacing.y;
        if std::mem::take(&mut self.scroll_to_item) {
            scroll = scroll
                .vertical_scroll_offset(((row + gap) * self.active as f32 - height * 0.36).max(0.));
        }
        scroll.show_rows(ui, row, count, |ui, range| {
            for i in range {
                let (rect, resp) =
                    ui.allocate_exact_size(vec2(ui.available_width(), row), Sense::click());
                let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
                let p = ui.painter();
                let entry = &self.diff.changes()[i];
                let choice = &self.choices[i];
                let selected = i == self.active;
                if selected || resp.hovered() {
                    p.rect_filled(rect, 8, if selected { t.selected } else { t.hover });
                }
                let color = if *choice == Choice::Undecided {
                    t.error
                } else if selected {
                    t.accent
                } else {
                    t.minor
                };
                glyph(
                    p,
                    rect.min + vec2(18., 18.),
                    if *choice == Choice::Undecided {
                        ph::WARNING_CIRCLE
                    } else {
                        ph::CHECK_CIRCLE
                    },
                    16.,
                    color,
                );
                short(
                    p,
                    rect.min + vec2(33., 17.),
                    &short_line(self.diff.local(), entry.local.start),
                    bold(13.5),
                    t.ink,
                    rect.width() - 40.,
                );
                short(
                    p,
                    rect.min + vec2(33., 38.),
                    decision(choice),
                    font(12.5),
                    color,
                    rect.width() - 38.,
                );
                if resp.clicked() {
                    self.select(i);
                    self.scroll_to_item = false;
                }
            }
        });
    }
    fn progress(&mut self, ui: &mut Ui, t: Palette) {
        let count = self.choices.len();
        let pending = self
            .choices
            .iter()
            .filter(|&c| *c == Choice::Undecided)
            .count();
        ui.horizontal(|ui| {
            ui.label(RichText::new(msg!("第 {0} / {1} 处", self.active + 1, count)).color(t.text));
            if ui
                .add_enabled(
                    count > 1,
                    Button::new(tr!("上一处")).min_size(vec2(64., 27.)),
                )
                .on_hover_text("Shift + F7")
                .clicked()
            {
                self.step(true);
            }
            if ui
                .add_enabled(
                    count > 1,
                    Button::new(tr!("下一处")).min_size(vec2(64., 27.)),
                )
                .on_hover_text("F7")
                .clicked()
            {
                self.step(false);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if pending == 0 {
                    ui.label(
                        RichText::new(tr!("已为每处选好结果"))
                            .font(font(13.))
                            .color(t.ok),
                    );
                } else if ui
                    .link(msg!("还有 {0} 处待选择  ·  跳转", pending))
                    .clicked()
                {
                    self.next_pending();
                }
            });
        });
    }

    fn body(&mut self, ui: &mut Ui, height: f32, t: Palette) {
        if self.choices.is_empty() {
            ui.add_space(14.);
            ui.label(tr!("当前正文与磁盘内容一致。确认后将更新文件状态。"));
            ui.add_space(14.);
            return;
        }
        self.progress(ui, t);
        ui.separator();
        let width = ui.available_width();
        let show_list = width >= 764. && self.choices.len() > 1;
        ui.horizontal_top(|ui| {
            ui.set_height(height);
            if show_list {
                ui.allocate_ui_with_layout(
                    vec2(151., height),
                    Layout::top_down(Align::Min),
                    |ui| {
                        ui.set_width(151.);
                        self.list(ui, height, t);
                    },
                );
                ui.separator();
            }
            let w = ui.available_width();
            ui.allocate_ui_with_layout(vec2(w, height), Layout::top_down(Align::Min), |ui| {
                ui.set_width(w);
                let max = (w - 12.).max(120.);
                ScrollArea::vertical()
                    .id_salt(("review-detail", self.active, self.page))
                    .max_height(height)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        ui.set_width(max);
                        ui.spacing_mut().item_spacing = vec2(9., 11.);
                        self.details(ui, t);
                    });
            });
        });
    }

    fn footer(&mut self, ui: &mut Ui, t: Palette, submit: bool) -> Action {
        let mut action = Action::Stay;
        let ready = !self.choices.contains(&Choice::Undecided);
        let wide = ui.available_width() > 660.;
        ui.separator();
        if self.confirm_cancel {
            ui.horizontal(|ui| {
                let actions = text_width(ui.painter(), tr!("继续核对"), font(14.))
                    + text_width(ui.painter(), tr!("放弃并退出"), font(14.))
                    + 60.;
                let width = (ui.available_width() - actions).max(120.);
                ui.allocate_ui_with_layout(vec2(width, 30.), Layout::top_down(Align::Min), |ui| {
                    ui.add(
                        Label::new(
                            RichText::new(tr!("退出将放弃手动编写的合并结果。")).color(t.error),
                        )
                        .wrap(),
                    );
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.button(tr!("继续核对")).clicked() {
                        self.confirm_cancel = false;
                    }
                    if ui.button(tr!("放弃并退出")).clicked() {
                        action = Action::Cancel;
                    }
                });
            });
            return action;
        }
        ui.horizontal(|ui| {
            let note = if wide {
                tr!("仅更新编辑器中的文稿。按 Ctrl + S 才会写回文件。")
            } else {
                tr!("只更新编辑器，原文件保持不变。")
            };
            let title = if self.choices.is_empty() {
                tr!("确认")
            } else {
                tr!("应用到编辑器")
            };
            let actions = (text_width(ui.painter(), title, font(14.)) + 20.).max(116.)
                + (text_width(ui.painter(), tr!("取消"), font(14.)) + 20.).max(78.)
                + 22.;
            let width = (ui.available_width() - actions).max(120.);
            ui.allocate_ui_with_layout(vec2(width, 30.), Layout::top_down(Align::Min), |ui| {
                ui.add(Label::new(RichText::new(note).font(font(12.5)).color(t.minor)).wrap());
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .add_enabled(
                        ready,
                        Button::new(RichText::new(title).color(Color32::WHITE))
                            .fill(t.button)
                            .min_size(vec2(116., 34.))
                            .corner_radius(7),
                    )
                    .on_disabled_hover_text(tr!("请先处理全部待选的改动"))
                    .on_hover_text("Ctrl + Enter")
                    .clicked()
                    || submit && ready
                {
                    action = Action::Apply;
                }
                if ui
                    .add_sized([78., 34.], Button::new(tr!("取消")).corner_radius(7))
                    .clicked()
                {
                    action = Action::Cancel;
                }
            });
        });
        action
    }
}

impl Panel {
    pub(super) fn draw(&mut self, ctx: &Context, t: Palette) -> Action {
        let screen = ctx.content_rect();
        let frame = Frame::popup(&ctx.global_style())
            .inner_margin(22)
            .corner_radius(14)
            .fill(t.panel)
            .stroke(Stroke::new(1., t.border));
        if !self.reviewing() {
            let loading = Modal::new(Id::unique("comparing"))
                .frame(frame)
                .show(ctx, |ui| {
                    ui.set_width(365.);
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(if self.data.is_none() {
                            tr!("正在比较本地与磁盘版本…")
                        } else {
                            tr!("正在准备合并结果…")
                        });
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.button(tr!("取消")).clicked()
                        })
                        .inner
                    })
                    .inner
                });
            return if loading.inner || loading.should_close() {
                Action::Cancel
            } else {
                Action::Stay
            };
        }
        let data = self.data.as_mut().unwrap();
        data.keyboard(ctx);
        let submit = ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::Enter));
        let mut notes: Vec<String> = vec![];
        if data.encoding != self.original_encoding {
            notes.push(msg!(
                "磁盘编码已变为 {0}，应用后将沿用该编码。",
                tr!(data.encoding.name())
            ));
        }
        if data.diff.coarse {
            notes.push(tr!("大段连续改动已合并显示，请逐页核对。").to_owned());
        }
        if let Some(msg) = &self.warning {
            notes.push(msg.clone());
        }
        let h = (screen.height() - 219. - (notes.len() as f32) * 28.).clamp(116., 384.);
        let w = (screen.width() - 90.).clamp(420., 954.);
        let modal = Modal::new(Id::unique(("review", &self.path)))
            .frame(frame)
            .show(ctx, |ui| {
                ui.set_width(w);
                ui.spacing_mut().item_spacing = vec2(10., 9.);
                ui.horizontal(|ui| {
                    ui.label(RichText::new(ph::GIT_DIFF).font(icon(23.)).color(t.accent));
                    ui.label(
                        RichText::new(tr!("比较磁盘版本"))
                            .font(bold(19.))
                            .color(t.ink),
                    );
                    ui.add(
                        Label::new(
                            RichText::new(model::file_name(&self.path))
                                .font(font(14.))
                                .color(t.minor),
                        )
                        .truncate(),
                    )
                    .on_hover_text(self.path.to_string_lossy());
                });
                for note in notes {
                    ui.label(RichText::new(note).font(font(13.)).color(t.error));
                }
                data.body(ui, h, t);
                data.footer(ui, t, submit)
            });
        let close = modal.should_close();
        if close || modal.inner == Action::Cancel {
            let has_manual = data.has_manual();
            if has_manual && (!data.confirm_cancel || close) {
                data.confirm_cancel = !data.confirm_cancel;
                return Action::Stay;
            }
            return Action::Cancel;
        }
        modal.inner
    }
}
