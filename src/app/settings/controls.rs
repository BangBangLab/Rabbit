//! Settings controls resize around translated text. Every switch has a stable
//! hit area and a keyboard-accessible label, including during animation.
use super::{Cmd, Page, Palette, bold, font, glyph, label, ph, short};
use eframe::egui::*;

pub(super) fn navigation(
    ui: &mut Ui,
    t: Palette,
    body: Rect,
    page: &mut Page,
    update: bool,
) -> Rect {
    if body.width() < 545. || body.height() < 265. {
        let bar = Rect::from_min_size(body.min + vec2(14., 10.), vec2(body.width() - 28., 34.));
        ui.scope_builder(UiBuilder::new().max_rect(bar), |ui| {
            ComboBox::from_id_salt("settings-nav")
                .width(bar.width())
                .selected_text(page.name())
                .show_ui(ui, |ui| {
                    for option in Page::ALL {
                        ui.selectable_value(page, option, option.name());
                    }
                });
        });
        return body.with_min_y(bar.bottom()).shrink2(vec2(12., 7.));
    }

    let width = (body.width() * 0.31).clamp(188., 210.);
    let left = body.with_max_x(body.left() + width);
    let corner = CornerRadius {
        sw: 16,
        ..CornerRadius::ZERO
    };
    ui.painter().rect_filled(left, corner, t.side);
    ui.painter()
        .vline(left.right(), left.y_range(), Stroke::new(1., t.border));
    let base = left.min + vec2(10., 14.);
    let item = vec2(width - 20., 42.);
    let step = 46.;
    let top = ui.ctx().animate_value_with_time(
        ui.scope_id().with("active-page"),
        *page as u8 as f32 * step,
        0.13,
    );
    ui.painter().rect_filled(
        Rect::from_min_size(base + vec2(0., top), item),
        9,
        t.selected,
    );
    for (i, option) in Page::ALL.into_iter().enumerate() {
        let rect = Rect::from_min_size(base + vec2(0., i as f32 * step), item);
        let res = ui
            .interact(rect, ui.scope_id().with(option), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        let active = *page == option;
        res.widget_info(|| WidgetInfo::selected(Role::Button, true, active, option.name()));
        if res.clicked() {
            *page = option;
            ui.ctx().request_repaint();
        }
        if !active && (res.hovered() || res.has_focus()) {
            ui.painter().rect_filled(rect, 9, t.hover);
        }
        let color = if active { t.accent } else { t.minor };
        glyph(
            ui.painter(),
            rect.left_center() + vec2(20., 0.),
            option.icon(),
            18.,
            color,
        );
        let available = rect.width()
            - 46.
            - if update && option == Page::Application {
                12.
            } else {
                0.
            };
        let name = ui.painter().layout(
            option.name().into(),
            if active { bold(14.) } else { font(14.) },
            color,
            available,
        );
        ui.painter().galley(
            rect.left_center() + vec2(37., -name.size().y / 2.),
            name,
            color,
        );
        if update && option == Page::Application {
            ui.painter()
                .circle_filled(rect.right_center() - vec2(11., 0.), 3.5, t.error);
        }
    }
    body.with_min_x(left.right()).shrink2(vec2(18., 14.))
}

pub(super) struct Options<'a> {
    ui: &'a mut Ui,
    t: Palette,
    choice: Option<Cmd>,
}

impl<'a> Options<'a> {
    pub(super) fn new(ui: &'a mut Ui, t: Palette) -> Self {
        ui.spacing_mut().item_spacing.y = 3.;
        Self {
            ui,
            t,
            choice: None,
        }
    }

    pub(super) fn finish(self) -> Option<Cmd> {
        self.choice
    }

    pub(super) fn language(&mut self, active: crate::app::i18n::Language) {
        use crate::app::i18n::Language;
        let w = self.ui.available_width();
        let picker_width = (w * 0.44).clamp(119., 176.);
        let title = self.ui.painter().layout(
            tr!("界面语言").into(),
            font(14.5),
            self.t.text,
            (w - picker_width - 38.).max(50.),
        );
        let (rect, _) = self
            .ui
            .allocate_exact_size(vec2(w, (title.size().y + 18.).max(43.)), Sense::hover());
        self.ui.painter().galley(
            rect.left_center() + vec2(11., -title.size().y * 0.5),
            title,
            self.t.text,
        );
        let area = Rect::from_min_size(
            pos2(rect.right() - picker_width - 12., rect.center().y - 15.),
            vec2(picker_width, 30.),
        );
        self.ui
            .scope_builder(UiBuilder::new().max_rect(area), |ui| {
                ui.spacing_mut().interact_size.y = 30.;
                ui.spacing_mut().button_padding.x = 10.;
                ComboBox::from_id_salt("interface-language")
                    .width(picker_width)
                    .height(300.)
                    .selected_text(active.native_name())
                    .show_ui(ui, |ui| {
                        for language in Language::ALL {
                            if ui
                                .selectable_label(language == active, language.native_name())
                                .clicked()
                            {
                                self.choice = Some(Cmd::UiLanguage(language));
                            }
                        }
                    });
            });
    }

    pub(super) fn product(&mut self, logo: TextureId) {
        self.ui.horizontal(|ui| {
            ui.add_space(10.);
            ui.image((logo, vec2(42., 42.)));
            ui.add_space(12.);
            ui.vertical(|ui| {
                ui.label(
                    RichText::new("Rabbit Markdown")
                        .font(bold(17.))
                        .color(self.t.ink),
                );
                ui.label(
                    RichText::new(concat!("v", env!("CARGO_PKG_VERSION"))).color(self.t.minor),
                );
            });
        });
        self.ui.add_space(12.);
    }

    pub(super) fn section(&mut self, title: &str) {
        self.ui.add_space(9.);
        let (r, _) = self
            .ui
            .allocate_exact_size(vec2(self.ui.available_width(), 33.), Sense::hover());
        self.ui
            .painter()
            .hline(r.x_range(), r.top(), Stroke::new(1., self.t.border));
        label(
            self.ui.painter(),
            r.left_center() + vec2(11., 4.),
            title,
            bold(13.),
            self.t.minor,
        );
    }

    pub(super) fn description(&mut self, description: &str) {
        let ui = &mut *self.ui;
        let g = ui.painter().layout(
            description.to_owned(),
            font(13.),
            self.t.minor,
            (ui.available_width() - 28.).max(60.),
        );
        let (r, _) =
            ui.allocate_exact_size(vec2(ui.available_width(), g.size().y + 8.), Sense::hover());
        ui.painter().galley(r.min + vec2(11., 0.), g, self.t.minor);
    }

    pub(super) fn button(&mut self, title: &str, cmd: Cmd, destructive: bool) {
        let color = if destructive {
            self.t.error
        } else {
            self.t.accent
        };
        self.ui.horizontal(|ui| {
            ui.add_space(10.);
            let text = RichText::new(title).font(font(14.)).color(color);
            let button = Button::new(text)
                .min_size(vec2(120., 32.))
                .fill(self.t.side)
                .stroke(Stroke::new(1., self.t.border))
                .corner_radius(7);
            let response = ui.add(button);
            if response.gained_focus() {
                response.scroll_to_me(None);
            }
            if response.has_focus() {
                ui.painter().rect_stroke(
                    response.rect,
                    7,
                    Stroke::new(1.5, color),
                    StrokeKind::Inside,
                );
            }
            if response.clicked() {
                self.choice = Some(cmd);
            }
        });
    }

    pub(super) fn link(&mut self, title: &str, detail: &str, cmd: Cmd) {
        let (rect, response) = self.row(title, if detail.is_empty() { 38. } else { 130. }, true);
        response.widget_info(|| WidgetInfo::labeled(Role::Button, true, title));
        let p = self.ui.painter();
        short(
            p,
            rect.right_center() - vec2(119., 0.),
            detail,
            font(13.),
            self.t.minor,
            82.,
        );
        glyph(
            p,
            rect.right_center() - vec2(18., 0.),
            ph::CARET_RIGHT,
            15.,
            self.t.muted,
        );
        if response.clicked() {
            self.choice = Some(cmd);
        }
    }

    pub(super) fn toggle(&mut self, title: &str, on: bool, cmd: Cmd) {
        self.dependent(title, on, true, cmd);
    }

    pub(super) fn dependent(&mut self, title: &str, on: bool, enabled: bool, cmd: Cmd) {
        let (rect, response) = self.row(title, 64., enabled);
        let checked = enabled && on;
        response.widget_info(|| WidgetInfo::selected(Role::CheckBox, enabled, checked, title));
        let center = rect.right_center() - vec2(30., 0.);
        let track = Rect::from_center_size(center, vec2(36., 21.));
        let slide = self
            .ui
            .ctx()
            .animate_bool_with_time(response.id, checked, 0.12);
        let tint = if !enabled {
            self.t.border
        } else if checked {
            self.t.button
        } else {
            self.t.muted
        };
        self.ui.painter().rect_filled(track, 11, tint);
        self.ui.painter().circle_filled(
            center + vec2(lerp(-7.5..=7.5, slide), 0.),
            8.,
            Color32::WHITE,
        );
        if enabled && response.clicked() {
            self.choice = Some(cmd);
        }
    }

    fn row(&mut self, title: &str, trailing: f32, enabled: bool) -> (Rect, Response) {
        let ui = &mut *self.ui;
        let t = self.t;
        let w = ui.available_width();
        let color = if enabled { t.text } else { t.muted };
        let g = ui.painter().layout(
            title.into(),
            font(14.5),
            color,
            (w - trailing - 15.).max(45.),
        );
        let (rect, response) = ui.allocate_exact_size(
            vec2(w, (g.size().y + 18.).max(43.)),
            if enabled {
                Sense::click()
            } else {
                Sense::hover()
            },
        );
        if response.has_focus() || enabled && response.hovered() {
            ui.painter().rect_filled(rect, 8, t.hover);
        }
        if response.gained_focus() {
            ui.scroll_to_rect(rect, None);
        }
        ui.painter()
            .galley(rect.left_center() + vec2(11., -g.size().y / 2.), g, color);
        (
            rect,
            if enabled {
                response.on_hover_cursor(CursorIcon::PointingHand)
            } else {
                response
            },
        )
    }
}
