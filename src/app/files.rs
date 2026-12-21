//! File and tab lifetime. Reading, saving, recovery and file watching
//! are separate operations, each with its own completion checks.
use super::{Dialog, Rabbit};
use eframe::egui::ViewportCommand;
use rabbit_markdown::convert::{self, pdf::PdfProgress};
use std::path::{Path, PathBuf};
mod drafts;
mod pictures;
pub(super) use pictures::PendingImage;
mod read;
mod watch;
mod write;

pub(super) struct Loading {
    pub(super) path: PathBuf,
    pub(super) route: Option<super::links::Route>,
    pub(super) preview: Option<u64>,
    pub(super) pdf: Option<PdfProgress>,
}

pub fn is_image(path: &Path) -> bool {
    matches!(
        convert::ext(path).as_str(),
        "jpg" | "jpeg" | "png" | "gif" | "webp" | "svg" | "bmp"
    )
}

impl Rabbit {
    pub(super) fn close(&mut self, index: usize) {
        if index >= self.session.tabs().len() {
            return;
        }
        if self.session.tabs()[index].saving {
            self.notice(tr!("保存完成后再关闭此文档"));
            return;
        }
        if self.session.tabs()[index].edit.dirty() {
            self.switch(index);
            self.overlays.dialog = Some(Dialog::Dirty(self.tab().id));
        } else {
            self.discard(index);
        }
    }
    pub(super) fn discard(&mut self, index: usize) {
        if index >= self.session.tabs().len() {
            return;
        }
        self.remember_close(index);
        if self.session.active_index() == index {
            self.overlays.viewer = None;
        }
        let next = self.session.discard(index);
        self.switch(next);
        if self.quitting {
            self.quit();
        }
    }
    pub(super) fn quit(&mut self) {
        if !self.quitting {
            self.prepare_exit();
        }
        self.quitting = true;
        if !self.jobs.is_idle() {
            for tab in self.session.tabs() {
                if !tab.edit.dirty()
                    && let Some(reading) = &tab.reading
                {
                    reading.cancel();
                }
            }
            self.notice(tr!("后台任务完成后将继续关闭"));
            return;
        }
        if let Some(i) = self.session.tabs().iter().position(|t| t.edit.dirty()) {
            self.switch(i);
            self.overlays.dialog = Some(Dialog::Dirty(self.tab().id));
            return;
        }
        self.exit = true;
        self.ctx.send_viewport_cmd(ViewportCommand::Close);
    }
}
