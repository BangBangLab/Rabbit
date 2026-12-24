//! View mode changes keep one editor and one active pane per tab.
use crate::app::{Menu, OpenMenu, Rabbit, Tab, theme::ColorTheme, view};
use eframe::egui::{Pos2, ViewportCommand};

impl Tab {
    pub(super) fn toggle_source(&mut self) {
        self.edit.clear_visual_selection();
        self.swap_view();
    }

    pub(super) fn single_view(&mut self, source: bool) {
        if self.view.source != source {
            self.toggle_source();
        }
        self.split = None;
        self.view.keep_visible(&self.edit);
    }

    pub(super) fn toggle_split(&mut self) {
        self.view.keep_visible(&self.edit);
        if self.split.take().is_none() {
            self.split = Some(Box::new(view::Split::new(&self.view)));
        }
    }

    fn swap_view(&mut self) {
        if let Some(split) = &mut self.split {
            split.swap(&mut self.view, true);
        } else {
            self.view.toggle();
        }
    }

    pub(super) fn show_rendered(&mut self) {
        if self.view.source {
            self.swap_view();
        }
    }
}

impl Rabbit {
    pub(super) fn set_ui_language(&mut self, language: crate::app::i18n::Language) {
        if language == self.prefs.language {
            return;
        }
        self.prefs.language = language;
        for tab in self.session.tabs_mut() {
            // Rows cache tooltips and labels. Keep anchors and the document intact.
            tab.view.release_rows();
            if let Some(split) = &mut tab.split {
                split.release_rows();
            }
        }
        self.overlays.toast = None;
        self.persist();
        self.ctx.request_repaint();
    }

    pub(in crate::app) fn set_colors(&mut self, theme: ColorTheme, dark: bool) {
        if self.prefs.color_theme == theme && self.prefs.dark == dark {
            return;
        }
        self.prefs.color_theme = theme;
        self.prefs.dark = dark;
        self.prefs.palette().apply(&self.ctx);
        self.sync_logo();
        self.persist();
        self.ctx.request_repaint();
    }

    pub(in crate::app) fn zoom(&mut self, steps: i8) {
        let amount = if steps == 0 {
            100
        } else {
            (self.prefs.zoom as i16 + steps as i16 * 10).clamp(70, 220) as u16
        };
        self.set_zoom(amount);
    }

    pub(super) fn set_zoom(&mut self, amount: u16) {
        self.prefs.zoom = amount;
        self.persist();
    }

    pub(super) fn open_width_menu(&mut self) {
        self.overlays.menu = Some(OpenMenu {
            kind: Menu::BodyWidth,
            at: self.ctx.content_rect().right_bottom() - eframe::egui::vec2(136., 5.),
            align_right: true,
        });
    }

    pub(super) fn open_color_menu(&mut self) {
        self.overlays.menu = Some(OpenMenu {
            kind: Menu::Colors,
            align_right: false,
            at: Pos2::ZERO,
        });
    }

    pub(super) fn toggle_fullscreen(&mut self) {
        self.window.full = !self.window.full;
        self.ctx
            .send_viewport_cmd(ViewportCommand::Fullscreen(self.window.full));
    }

    pub(super) fn refresh_media(&mut self) {
        self.media.clear();
        self.tab_mut().view.invalidate();
        self.notice(tr!("已刷新图片与公式"));
    }
}
