//! A live preview keeps the document visible while choosing an accent.
use crate::app::{Rabbit, theme::*};
use eframe::egui::*;
use egui_phosphor::regular as ph;

const COLUMNS: usize = 3;

fn swatch(ui: &mut Ui, t: Palette, theme: ColorTheme, width: f32) -> bool {
    let sample = theme.palette(t.dark);
    let selected = t.color_theme == theme;
    let (card, response) = ui.allocate_exact_size(vec2(width, 84.), Sense::click());
    response.widget_info(|| WidgetInfo::selected(Role::RadioButton, true, selected, theme.name()));
    let response = response.on_hover_cursor(CursorIcon::PointingHand);
    let p = ui.painter();
    p.rect_filled(card, 9, sample.paper);
    let border = if selected || response.hovered() || response.has_focus() {
        sample.accent
    } else {
        sample.border
    };
    p.rect_stroke(
        card,
        9,
        Stroke::new(if selected { 2. } else { 1. }, border),
        StrokeKind::Inside,
    );
    let x = card.left() + 12.;
    let y = card.top() + 24.;
    label(p, pos2(x, y), "Aa", bold(21.), sample.accent);
    let line = |dy, length, color| {
        p.rect_filled(
            bounds(x + 36., y + dy, (width - 60.) * length, 3.),
            2,
            color,
        );
    };
    line(-7., 1., sample.marker);
    line(0., 0.74, sample.marker);
    line(7., 0.48, sample.accent);
    let base = card.bottom() - 20.;
    short(
        p,
        pos2(x, base),
        theme.name(),
        font(13.5),
        sample.text,
        width - 44.,
    );
    let dot = pos2(card.right() - 19., base);
    p.circle_filled(dot, if selected { 9. } else { 5.5 }, sample.button);
    if selected {
        glyph(p, dot, ph::CHECK, 13., Color32::WHITE);
    }
    response.clicked()
}

impl Rabbit {
    pub(in crate::app::chrome) fn colors_popup(&mut self, ui: &Ui, t: Palette) {
        let screen = ui.max_rect();
        let card_width = ColorTheme::ALL
            .iter()
            .map(|theme| text_width(ui.painter(), theme.name(), font(13.5)) + 46.)
            .fold(108., f32::max);
        let width = (card_width * COLUMNS as f32 + 18.).min(screen.width() - 50.);
        let size = vec2(width + 34., 260.);
        let (anchor, offset) = if self.sidebar_visible(screen) {
            (Align2::LEFT_BOTTOM, vec2(14., -55.))
        } else {
            (Align2::RIGHT_TOP, vec2(-14., 54.))
        };
        let mut next = t.color_theme;
        let mut dark = t.dark;
        let mut close = false;
        let popup = Area::new(Id::unique("color-theme-panel"))
            .anchor(anchor, offset)
            .default_size(size)
            .order(Order::Foreground)
            .movable(false)
            .show(ui.ctx(), |ui| {
                Frame::popup(ui.style())
                    .inner_margin(16)
                    .corner_radius(13)
                    .fill(t.panel)
                    .stroke(Stroke::new(1., t.border))
                    .show(ui, |ui| {
                        ui.set_width(width);
                        ui.spacing_mut().item_spacing = vec2(9., 10.);
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(tr!("主题配色")).font(bold(16.)).color(t.ink));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let (rect, _) =
                                    ui.allocate_exact_size(vec2(28., 28.), Sense::hover());
                                close = icon_button(
                                    ui,
                                    t,
                                    "close-colors",
                                    rect,
                                    ph::X,
                                    tr!("关闭"),
                                    false,
                                );
                                for (night, name) in [(true, tr!("深色")), (false, tr!("浅色"))]
                                {
                                    let active = t.dark == night;
                                    let button = Button::new(
                                        RichText::new(name).font(font(13.5)).color(if active {
                                            t.accent
                                        } else {
                                            t.text
                                        }),
                                    )
                                    .fill(if active { t.selected } else { t.code_bg })
                                    .stroke(Stroke::NONE)
                                    .corner_radius(7);
                                    if ui.add_sized([56., 29.], button).clicked() {
                                        dark = night;
                                    }
                                }
                            });
                        });
                        for row in ColorTheme::ALL.chunks(COLUMNS) {
                            ui.horizontal(|ui| {
                                let card_width = (width - 18.) / COLUMNS as f32;
                                for &theme in row {
                                    if swatch(ui, t, theme, card_width) {
                                        next = theme;
                                    }
                                }
                            });
                        }
                    });
            });
        let themes = ColorTheme::ALL;
        let step = ui.input(|i| {
            let pressed = |key| i.key_pressed(key) as isize;
            pressed(Key::ArrowRight) - pressed(Key::ArrowLeft)
                + COLUMNS as isize * (pressed(Key::ArrowDown) - pressed(Key::ArrowUp))
        });
        if step != 0 {
            let index = themes.iter().position(|&c| c == next).unwrap_or_default();
            next = themes[(index as isize + step).rem_euclid(themes.len() as isize) as usize];
        }
        self.set_colors(next, dark);
        if close
            || ui.input(|i| {
                i.pointer.any_pressed()
                    && i.pointer
                        .interact_pos()
                        .is_some_and(|p| !popup.response.rect.contains(p))
            })
        {
            self.overlays.menu = None;
        }
    }
}
