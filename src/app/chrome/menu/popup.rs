//! Draw the active command menu and commit at most one user choice.
use super::{Menu, Rabbit};
use crate::app::{OpenMenu, theme::*};
use eframe::egui::*;
use egui_phosphor::regular as ph;
const ROW: f32 = 34.;
const INSET: f32 = 7.; // 6 pt margin + 1 pt frame

fn menu_rect(screen: Rect, menu: OpenMenu, rows: usize, preferred: f32) -> Rect {
    let room = screen.shrink(6.);
    let anchor_y = menu.at.y.min(room.bottom()).max(room.top());
    let width = match menu.kind {
        Menu::Zoom => 152.,
        Menu::Heading => 177.,
        Menu::Recent | Menu::Tabs | Menu::Encoding | Menu::File => 277.,
        _ => 249.,
    };
    let width = room.width().min(preferred.clamp(width, 465.));
    let x = menu.at.x - if menu.align_right { width } else { 0. };
    let height = (rows as f32 * ROW + 2. * INSET).min(room.height());
    let below = room.bottom() - anchor_y;
    // menu_at places the anchor 5 pt below a 30 pt button.
    let above = anchor_y - 40. - room.top();
    let (y, height) = if below >= height || anchor_y <= room.top() + 96. {
        (anchor_y, height.min(below))
    } else if above >= height || anchor_y >= room.bottom() - 96. {
        let h = height.min(above);
        (anchor_y - 40. - h, h)
    } else {
        // A context menu in the middle of a short window may span its anchor.
        (room.bottom() - height, height)
    };
    Rect::from_min_size(
        pos2(
            x.min(room.right() - width).max(room.left()),
            y.max(room.top()),
        ),
        vec2(width.max(2. * INSET), height.max(2. * INSET)),
    )
}

impl Rabbit {
    pub(in crate::app::chrome) fn menu_popup(&mut self, ui: &Ui, t: Palette) {
        let screen = ui.max_rect();
        let ctx = ui.ctx();
        if let Some(menu) = self.overlays.menu {
            if menu.kind == Menu::BodyWidth {
                self.width_popup(ui, t, menu);
                return;
            }
            if menu.kind == Menu::Colors {
                self.colors_popup(ui, t);
                return;
            }
            let entries = self.entries(menu);
            let mut chosen = None;
            let mut preferred = 0f32;
            for item in &entries {
                let hint = text_width(ui.painter(), item.hint, font(11.5));
                preferred =
                    preferred.max(text_width(ui.painter(), &item.name, font(13.5)) + hint + 92.);
            }
            let rect = menu_rect(screen, menu, entries.len(), preferred);
            let id = Id::unique(("popup", menu.kind));
            let layer = LayerId::new(Order::Foreground, id);
            let opening = !ctx.memory(|m| m.areas().visible_last_frame(&layer));
            let popup = Area::new(id)
                .fixed_pos(rect.min)
                .default_size(rect.size())
                .order(Order::Foreground)
                .movable(false)
                .show(ctx, |ui| {
                    Frame::popup(ui.style())
                        .fill(t.panel)
                        .inner_margin(6)
                        .corner_radius(10)
                        .stroke(Stroke::new(1., t.border))
                        .show(ui, |ui| {
                            // Override egui's 400 pt default and any stale area size
                            // after a resize. Reserve space for a visible scrollbar.
                            ui.set_width(rect.width() - 2. * INSET);
                            ui.set_height(rect.height() - 2. * INSET);
                            ui.spacing_mut().item_spacing = Vec2::ZERO;
                            ui.spacing_mut().scroll = style::ScrollStyle::solid();
                            let mut scroll = ScrollArea::vertical().auto_shrink([false, false]);
                            if opening {
                                scroll = scroll.vertical_scroll_offset(0.);
                            }
                            scroll.show(ui, |ui| {
                                for item in &entries {
                                    let (r, resp) = ui.allocate_exact_size(
                                        vec2(ui.available_width(), ROW),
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
                                    let room = r.width()
                                        - 56.
                                        - if item.checked {
                                            18.
                                        } else {
                                            text_width(ui.painter(), item.hint, font(11.5))
                                        };
                                    let resp = if text_width(ui.painter(), &item.name, font(13.5))
                                        > room
                                    {
                                        resp.on_hover_text(&item.name)
                                    } else {
                                        resp
                                    };
                                    short(
                                        ui.painter(),
                                        pos2(r.left() + 36., r.center().y),
                                        &item.name,
                                        font(13.5),
                                        color,
                                        room,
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
                self.overlays.menu = None;
            }
        }
    }
}
