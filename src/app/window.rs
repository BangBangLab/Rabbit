//! Transient viewport and sidebar state. Persistent settings belong to Preferences.
use eframe::egui::{Context, ViewportCommand};

#[derive(Default)]
pub(super) struct WindowState {
    pub(super) focus_mode: bool,
    pub(super) full: bool,
    pub(super) show_recent: bool,
    pub(super) tab_scroll: f32,
    pub(super) resize_start: Option<f32>,
    cached_title: String,
}

impl WindowState {
    pub(super) fn update_title(&mut self, ctx: &Context, title: &str, dirty: bool) {
        let next = format!("{}{}  ·  Rabbit", if dirty { "●  " } else { "" }, title);
        if self.cached_title != next {
            ctx.send_viewport_cmd(ViewportCommand::Title(next.clone()));
            self.cached_title = next;
        }
    }
}
