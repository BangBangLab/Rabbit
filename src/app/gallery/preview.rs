//! Render the draft after a short input delay and gate insertion on readiness.
use super::{Gallery, Kind};
use crate::app::{
    art::{self, ArtCache, Status},
    theme::*,
};
use eframe::egui::*;

impl Gallery {
    pub(super) fn preview(
        &self,
        ui: &Ui,
        t: Palette,
        rect: Rect,
        cache: &mut ArtCache,
        now: f64,
    ) -> bool {
        let p = ui.painter();
        p.rect_filled(rect, 8, t.paper);
        stroke(p, rect, 8, t.border);
        let status = if let Err(error) = self.markup() {
            Status::Error(error.into())
        } else if now - self.last_input < 0.13 {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(132));
            Status::Waiting
        } else {
            let data = self.entries[self.index].source();
            let key = match self.kind {
                Kind::Equation => art::Key::Math(data, !self.inline, t.dark),
                Kind::Diagram => art::Key::Diagram(data, t.dark),
                Kind::OpenUi => art::Key::OpenUi(data, t.dark),
            };
            cache.get(key)
        };
        match status {
            Status::Ready(texture) => {
                let size = texture.fit(
                    match self.kind {
                        Kind::Equation => 2.1,
                        Kind::Diagram => 1.35,
                        Kind::OpenUi => 1.0,
                    },
                    (rect.size() - vec2(32., 20.)).max(Vec2::splat(1.)),
                );
                p.image(
                    texture.handle.id(),
                    Rect::from_center_size(rect.center(), size),
                    bounds(0., 0., 1., 1.),
                    Color32::WHITE,
                );
                true
            }
            Status::Error(message) => {
                let mut job = text::LayoutJob::simple(
                    message.to_string(),
                    font(13.),
                    t.error,
                    (rect.width() - 52.).max(1.),
                );
                job.wrap.max_rows = ((rect.height() - 16.) / 21.).floor().max(1.) as usize;
                let text = p.layout_job(job);
                p.galley(rect.center() - text.size() * 0.5, text, t.error);
                ui.interact(rect, ui.scope_id().with("preview-error"), Sense::hover())
                    .on_hover_text(message.to_string());
                false
            }
            Status::Waiting | Status::Blocked => {
                p.text(
                    rect.center(),
                    Align2::CENTER_CENTER,
                    tr!("正在预览…"),
                    font(13.),
                    t.muted,
                );
                false
            }
        }
    }
}
