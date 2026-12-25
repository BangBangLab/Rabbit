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
    dialog_parent: Option<rfd::FileDialog>,
}

impl WindowState {
    pub(super) fn update_title(&mut self, ctx: &Context, title: &str, dirty: bool) {
        let next = format!("{}{}  ·  Rabbit", if dirty { "●  " } else { "" }, title);
        if self.cached_title != next {
            ctx.send_viewport_cmd(ViewportCommand::Title(next.clone()));
            self.cached_title = next;
        }
    }

    pub(super) fn set_dialog_parent(&mut self, frame: &eframe::Frame) {
        // rfd 0.17's synchronous macOS backend calls both
        // beginSheetModalForWindow and runModal when a parent is set, and its
        // Wayland exporter (disabled in Cargo.toml) drops the Wayland
        // connection before destroying the exported handle. Keep native parent
        // binding on Windows (HWND) and Linux X11 (xdg-desktop-portal).
        #[cfg(not(target_os = "macos"))]
        {
            self.dialog_parent = Some(rfd::FileDialog::new().set_parent(frame));
        }
        #[cfg(target_os = "macos")]
        {
            let _ = frame;
            self.dialog_parent = None;
        }
    }

    #[cfg(test)]
    pub(super) fn set_dialog_template(&mut self, dialog: rfd::FileDialog) {
        self.dialog_parent = Some(dialog);
    }

    pub(super) fn clear_dialog_parent(&mut self) {
        self.dialog_parent = None;
    }

    /// Build a native file dialog owned by the current frame's window.
    /// Callers must consume it synchronously inside `App::ui` and never store
    /// or move it across frames or threads.
    pub(super) fn file_dialog(&self) -> rfd::FileDialog {
        self.dialog_parent.clone().unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_dialog_clones_active_template_and_clears_on_reset() {
        let mut state = WindowState::default();
        assert!(!format!("{:?}", state.file_dialog()).contains("probe-parent"));

        state.set_dialog_template(rfd::FileDialog::new().set_title("probe-parent"));
        assert!(format!("{:?}", state.file_dialog()).contains("probe-parent"));

        state.clear_dialog_parent();
        assert!(!format!("{:?}", state.file_dialog()).contains("probe-parent"));
    }
}
