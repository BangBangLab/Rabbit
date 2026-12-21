//! A non-modal popover leaves the document visible while its lines reflow.
use crate::app::{OpenMenu, Rabbit, theme::*, width::Width};
use eframe::egui::*;

impl Rabbit {
    pub(in crate::app::chrome) fn width_popup(&mut self, ui: &Ui, t: Palette, menu: OpenMenu) {
        let screen = ui.max_rect();
        let choices = Width::PRESETS.map(|(value, name)| {
            let label = tr!(name);
            (
                value,
                label,
                (text_width(ui.painter(), label, font(13.)) + 16.).max(68.),
            )
        });
        let panel_width = choices.iter().map(|item| item.2).sum::<f32>() + 20.;
        let x = (menu.at.x.min(screen.right() - 142.) - panel_width - 34.).max(screen.left() + 8.);
        let y = (menu.at.y.min(screen.bottom()) - 178.).max(screen.top() + 8.);
        let width = self.prefs.body_width;
        let mut next = width;
        let mut percent = match width {
            Width::Percent(n) => n,
            _ => self
                .tab()
                .view
                .width_ratio()
                .unwrap_or(80)
                .clamp(Width::MIN, 100),
        };
        let popup = Area::new(Id::unique("body-width-panel"))
            .fixed_pos(pos2(x, y))
            .order(Order::Foreground)
            .movable(false)
            .show(ui.ctx(), |ui| {
                Frame::popup(ui.style())
                    .inner_margin(16)
                    .corner_radius(12)
                    .fill(t.panel)
                    .stroke(Stroke::new(1., t.border))
                    .show(ui, |ui| {
                        ui.set_width(panel_width);
                        ui.spacing_mut().item_spacing = vec2(6., 12.);
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(tr!("正文宽度")).font(bold(15.)).color(t.ink));
                            ui.label(
                                RichText::new(format!("{percent}%"))
                                    .font(bold(14.))
                                    .color(t.accent),
                            );
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui.link(tr!("恢复默认")).clicked() {
                                    next = Width::Auto;
                                }
                            });
                        });
                        ui.horizontal(|ui| {
                            for (value, name, w) in choices {
                                let active = width == value;
                                let button = Button::new(
                                    RichText::new(name).font(font(13.)).color(if active {
                                        t.accent
                                    } else {
                                        t.text
                                    }),
                                )
                                .fill(if active { t.selected } else { t.code_bg })
                                .stroke(Stroke::NONE)
                                .corner_radius(6);
                                if ui.add_sized([w, 31.], button).clicked() {
                                    next = value;
                                }
                            }
                        });
                        ui.horizontal(|ui| {
                            let old = percent;
                            if ui
                                .add_sized([28., 26.], Button::new("−"))
                                .on_hover_text(tr!("收窄 5%"))
                                .clicked()
                            {
                                percent = percent.saturating_sub(5).max(Width::MIN);
                            }
                            ui.spacing_mut().slider_width = panel_width - 70.;
                            ui.visuals_mut().selection.bg_fill = t.accent;
                            ui.add(
                                Slider::new(&mut percent, Width::MIN..=100)
                                    .show_value(false)
                                    .trailing_fill(true),
                            );
                            if ui
                                .add_sized([28., 26.], Button::new("+"))
                                .on_hover_text(tr!("加宽 5%"))
                                .clicked()
                            {
                                percent = (percent + 5).min(100);
                            }
                            if old != percent {
                                next = Width::Percent(percent);
                            }
                        });
                    });
            });
        if next != width {
            self.prefs.body_width = next;
            let tab = self.tab_mut();
            tab.view.width_changed(tab.edit.sel.head);
            self.persist();
            ui.ctx().request_repaint();
        }
        if ui.input(|i| {
            i.pointer.any_pressed()
                && i.pointer
                    .interact_pos()
                    .is_some_and(|at| !popup.response.rect.contains(at))
                || i.key_pressed(Key::Enter)
        }) {
            self.overlays.menu = None;
        }
    }
}
