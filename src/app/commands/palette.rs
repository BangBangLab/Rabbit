//! Command palette layout, keyboard navigation and selection.
use super::{Commands, Context};
use crate::app::{Cmd, theme::*};
use eframe::egui::*;
use egui_phosphor::regular as ph;

impl Commands {
    fn query_field(&mut self, ui: &mut Ui, t: Palette) -> (bool, bool) {
        let (top, _) = ui.allocate_exact_size(vec2(ui.available_width(), 47.), Sense::hover());
        glyph(
            ui.painter(),
            pos2(top.left() + 18., top.center().y),
            if self.language.is_some() {
                ph::CODE_BLOCK
            } else if self.heading {
                ph::LIST_DASHES
            } else {
                ph::MAGNIFYING_GLASS
            },
            22.,
            t.accent,
        );
        let exit = bounds(top.right() - 36., top.top() + 7., 32., 32.);
        let close = icon_button(ui, t, "quit-palette", exit, ph::X, tr!("关闭  Esc"), false);
        let field = bounds(top.left() + 42., top.top() + 4., top.width() - 84., 40.);
        let response = ui.put(
            field,
            TextEdit::singleline(&mut self.query)
                .id_salt("command-input")
                .font(font(17.))
                .frame(Frame::new().inner_margin(Margin::symmetric(3, 8)))
                .hint_text(if self.language.is_some() {
                    tr!("搜索代码语言，或输入自定义标记")
                } else if self.heading {
                    tr!("搜索文档标题")
                } else {
                    tr!("搜索操作，或输入 # 查找标题")
                })
                .desired_width(field.width()),
        );
        if self.focus || !response.has_focus() {
            self.focus = false;
            response.request_focus();
        }
        ui.painter()
            .hline(top.x_range(), top.bottom(), Stroke::new(1., t.border));
        ui.add_space(8.);
        (response.changed(), close)
    }
    pub fn show(&mut self, context: Context<'_>, t: Palette, ui: &Ui) -> (bool, Option<Cmd>) {
        let area = ui.max_rect();
        let mut command = None;
        let mut close = false;
        let response = Modal::new(Id::unique("command-search"))
            .frame(
                Frame::popup(ui.style())
                    .fill(t.panel)
                    .corner_radius(14)
                    .stroke(Stroke::new(1., t.border))
                    .inner_margin(10),
            )
            .show(ui.ctx(), |ui| {
                ui.set_width((area.width() - 74.).clamp(280., 550.));
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                let (reset, closed) = self.query_field(ui, t);
                close = closed;
                let options = self.choices(&context);
                let n = options.len();
                let (up, down, enter) = ui.input(|i| {
                    (
                        i.key_pressed(Key::ArrowUp),
                        i.key_pressed(Key::ArrowDown),
                        i.key_pressed(Key::Enter),
                    )
                });
                if reset || self.selected >= n {
                    self.selected = 0;
                }
                if n > 0 {
                    if up {
                        self.selected = (self.selected + n - 1) % n;
                    }
                    if down {
                        self.selected = (self.selected + 1) % n;
                    }
                    if enter {
                        command = Some(options[self.selected].cmd.clone());
                    }
                }
                let height = (area.height() - 167.).clamp(99., 352.);
                ScrollArea::vertical()
                    .max_height(height)
                    .min_scrolled_height(height)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        if n == 0 {
                            ui.add_space(28.);
                            ui.vertical_centered(|ui| {
                                ui.label(
                                    RichText::new(if self.language.is_some() {
                                        tr!("试试 Python、Rust 或 js")
                                    } else if self.heading {
                                        tr!("没有匹配的标题")
                                    } else {
                                        tr!("没有找到操作，试试“表格”或“导出”")
                                    })
                                    .color(t.muted),
                                );
                            });
                        }
                        for (i, opt) in options.iter().enumerate() {
                            let (r, resp) = ui.allocate_exact_size(
                                vec2(ui.available_width(), 39.),
                                Sense::click(),
                            );
                            let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
                            let selected = self.selected == i;
                            if selected && (up || down || reset) {
                                ui.scroll_to_rect(r, None);
                            }
                            if !ui.is_rect_visible(r) {
                                continue;
                            }
                            let p = ui.painter();
                            if selected || resp.hovered() {
                                p.rect_filled(r, 7, if selected { t.selected } else { t.hover });
                            }
                            let color = if selected { t.accent } else { t.text };
                            glyph(
                                p,
                                pos2(r.left() + 21., r.center().y),
                                opt.icon,
                                18.,
                                if selected { t.accent } else { t.minor },
                            );
                            short(
                                p,
                                pos2(r.left() + 42., r.center().y),
                                &opt.label,
                                font(14.),
                                color,
                                r.width() - 185.,
                            );
                            p.text(
                                pos2(r.right() - 14., r.center().y),
                                Align2::RIGHT_CENTER,
                                &opt.hint,
                                font(12.),
                                t.muted,
                            );
                            if resp.clicked() {
                                command = Some(opt.cmd.clone());
                            }
                        }
                    });
                ui.add_space(6.);
                let (r, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 30.), Sense::hover());
                ui.painter()
                    .hline(r.x_range(), r.top(), Stroke::new(1., t.border));
                label(
                    ui.painter(),
                    pos2(r.left() + 13., r.center().y + 3.),
                    tr!("↑ ↓  选择       Enter  执行       Esc  关闭"),
                    font(12.),
                    t.muted,
                );
                ui.painter().text(
                    pos2(r.right() - 13., r.center().y + 3.),
                    Align2::RIGHT_CENTER,
                    msg!("{0}{1} 项", n, if n >= 500 { "+" } else { "" }),
                    font(12.),
                    t.muted,
                );
            });
        (
            close || response.should_close() || command.is_some(),
            command,
        )
    }
}
