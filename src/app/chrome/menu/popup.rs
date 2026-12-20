//! Draw the active command menu and commit at most one user choice.
use super::{Menu, Rabbit};
use crate::app::theme::*;
use eframe::egui::*;
use egui_phosphor::regular as ph;
impl Rabbit {
    pub(in crate::app::chrome) fn menu_popup(&mut self, ui: &Ui, t: Palette) {
        let screen = ui.max_rect();
        let ctx = ui.ctx();
        if let Some(menu) = self.menu {
            if menu.kind == Menu::BodyWidth {
                self.width_popup(ui, t, menu);
                return;
            }
            let entries = self.entries(menu.kind);
            let mut chosen = None;
            let w = match menu.kind {
                Menu::Zoom => 150.,
                Menu::Heading => 175.,
                Menu::Recent | Menu::Tabs | Menu::Encoding | Menu::File => 275.,
                _ => 247.,
            };
            let h = (entries.len() as f32 * 34. + 12.).min(screen.height() - 20.);
            let x = (menu.at.x - if menu.align_right { w } else { 0. })
                .clamp(screen.left() + 6., screen.right() - w - 6.);
            let y = if menu.at.y + h > screen.bottom() - 6. && menu.at.y > h + 34. {
                menu.at.y - h - 38.
            } else {
                menu.at.y.min(screen.bottom() - h - 6.)
            }
            .max(5.);
            let popup = Area::new(Id::unique(("popup", menu.kind)))
                .fixed_pos(pos2(x, y))
                .order(Order::Foreground)
                .movable(false)
                .show(ctx, |ui| {
                    Frame::popup(ui.style())
                        .fill(t.panel)
                        .inner_margin(6)
                        .corner_radius(10)
                        .stroke(Stroke::new(1., t.border))
                        .show(ui, |ui| {
                            ui.set_width(w - 12.);
                            ui.spacing_mut().item_spacing = Vec2::ZERO;
                            ScrollArea::vertical()
                                .max_height(h - 12.)
                                .auto_shrink([false, true])
                                .show(ui, |ui| {
                                    for item in &entries {
                                        let (r, resp) = ui.allocate_exact_size(
                                            vec2(w - 12., 34.),
                                            Sense::click(),
                                        );
                                        let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
                                        if resp.hovered() {
                                            ui.painter().rect_filled(r, 6, t.hover);
                                        }
                                        let color = if item.checked { t.accent } else { t.text };
                                        glyph(
                                            ui.painter(),
                                            pos2(r.left() + 17., r.center().y),
                                            item.icon,
                                            17.,
                                            if item.checked { t.accent } else { t.minor },
                                        );
                                        short(
                                            ui.painter(),
                                            pos2(r.left() + 36., r.center().y),
                                            &item.name,
                                            font(13.5),
                                            color,
                                            r.width()
                                                - if item.hint.is_empty() { 68. } else { 109. },
                                        );
                                        if item.checked {
                                            glyph(
                                                ui.painter(),
                                                pos2(r.right() - 16., r.center().y),
                                                ph::CHECK,
                                                15.,
                                                t.accent,
                                            );
                                        } else if !item.hint.is_empty() {
                                            ui.painter().text(
                                                pos2(r.right() - 10., r.center().y),
                                                Align2::RIGHT_CENTER,
                                                item.hint,
                                                font(11.5),
                                                t.muted,
                                            );
                                        }
                                        if resp.clicked() {
                                            chosen = Some(item.action.clone());
                                        }
                                    }
                                });
                        });
                });
            if let Some(cmd) = chosen {
                self.apply(cmd);
            } else if ui.input(|i| {
                i.pointer.any_pressed()
                    && i.pointer
                        .interact_pos()
                        .is_some_and(|p| !popup.response.rect.contains(p))
            }) {
                self.menu = None;
            }
        }
    }
}
