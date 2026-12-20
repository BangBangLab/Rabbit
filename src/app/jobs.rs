//! Main-thread dispatcher for completed background jobs and progress events.
//! Each file operation reconciles the result in the module that initiated it.
use super::{Rabbit, Tab};
use anyhow::Result;
use rabbit_markdown::{
    buffer::Buffer,
    convert,
    search::Matches,
    storage::{Encoding, Stamp},
    syntax::Structure,
};
use std::path::PathBuf;
mod index;

pub type Outcome<T> = std::result::Result<T, String>;
/// Only workers started by `background` return a Completion. Progress updates
/// and independent reads must never decrement the number of outstanding jobs.
pub enum Completion {
    CopiedFormatted(Option<u32>, Outcome<convert::clipboard::Formatted>),
    ParsedClipboard(super::clipboard::Pending, Outcome<convert::Imported>),
    BatchFinished(Outcome<()>),
    VolumesFinished(Outcome<convert::volumes::Completed>),
    CopiedImage(Outcome<eframe::egui::ColorImage>),
    Localized(
        Box<super::files::PendingImage>,
        Outcome<(rabbit_markdown::assets::Scratch, String)>,
    ),
    Reloaded {
        id: u64,
        revision: u64,
        path: PathBuf,
        result: Outcome<Box<Tab>>,
    },
    Recovered(Outcome<(Vec<Tab>, Vec<String>)>),
    Drafted {
        id: u64,
        revision: u64,
        stamp: Option<Stamp>,
        result: Outcome<()>,
    },
    Opened(PathBuf, Outcome<(Box<Tab>, Vec<String>)>),
    Saved {
        id: u64,
        buf: Buffer,
        path: PathBuf,
        encoding: Encoding,
        result: Outcome<(Stamp, rabbit_markdown::assets::Images)>,
        close: bool,
    },
    Exported(PathBuf, Outcome<Vec<String>>),
    Bundled(PathBuf, Outcome<Vec<String>>),
}

pub enum Message {
    DefaultEditor(Outcome<&'static str>),
    Done(Completion),
    BatchStarted(usize),
    BatchItem(super::batch::Item),
    Disk {
        id: u64,
        path: PathBuf,
        expected: Option<Stamp>,
        stamp: Option<Stamp>,
    },
    Preview(PathBuf, Box<Tab>),
    Indexed {
        id: u64,
        revision: u64,
        syntax: Option<Structure>,
        count: Option<usize>,
    },
    Found {
        serial: u64,
        result: Outcome<Matches>,
    },
    Replaced {
        serial: u64,
        id: u64,
        result: Outcome<Box<rabbit_markdown::edit::PreparedEdits>>,
    },
}
pub fn guarded<T>(f: impl FnOnce() -> Result<T>) -> Outcome<T> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f))
        .map_err(|_| "处理文件时出现异常，原文档没有改变。".to_string())
        .and_then(|r| r.map_err(|e| format!("{e:#}")))
}

impl Rabbit {
    /// Return whether the worker was started. Only started jobs must be awaited.
    pub(super) fn background(
        &mut self,
        task: impl FnOnce() -> Completion + Send + 'static,
    ) -> bool {
        let sender = self.send.clone();
        let ctx = self.ctx.clone();
        let worker = std::thread::Builder::new()
            .name("rabbit-file".into())
            .stack_size(24 * 1024 * 1024)
            .spawn(move || {
                let _ = sender.send(Message::Done(task()));
                ctx.request_repaint();
            });
        match worker {
            Ok(_) => {
                self.pending += 1;
                true
            }
            Err(e) => {
                self.error(format!("无法启动后台任务。{e}"));
                false
            }
        }
    }

    fn completed(&mut self, result: Completion) {
        debug_assert!(self.pending != 0);
        self.pending = self.pending.saturating_sub(1);
        match result {
            Completion::CopiedFormatted(seq, result) => self.finish_copy(seq, result),
            Completion::ParsedClipboard(location, result) => self.finish_paste(location, result),
            Completion::BatchFinished(outcome) => self.batch_done(outcome),
            Completion::VolumesFinished(outcome) => self.volumes_done(outcome),
            Completion::Localized(target, result) => self.finish_local_picture(*target, result),
            Completion::CopiedImage(result) => match result {
                Ok(image) => {
                    self.ctx.copy_image(image);
                    self.notice("已复制图片");
                }
                Err(e) => self.error(e),
            },
            Completion::Reloaded {
                id,
                revision,
                path,
                result,
            } => self.reload_finished(id, revision, path, result),
            Completion::Recovered(result) => self.recovered(result),
            Completion::Drafted {
                id,
                revision,
                stamp,
                result,
            } => self.drafted(id, revision, stamp, result),
            Completion::Opened(path, result) => self.opened(path, result),
            Completion::Saved {
                id,
                buf,
                path,
                encoding,
                result,
                close,
            } => self.save_finished(id, buf, path, encoding, result, close),
            Completion::Exported(path, result) => self.export_finished(path, result),
            Completion::Bundled(path, result) => self.bundle_finished(path, result),
        }
    }

    pub(super) fn poll(&mut self) {
        while let Ok(msg) = self.recv.try_recv() {
            match msg {
                Message::Done(result) => self.completed(result),
                Message::DefaultEditor(Ok(message)) => self.notice(message),
                Message::DefaultEditor(Err(message)) => self.error(message),
                Message::BatchStarted(count) => self.batch.started = count,
                Message::BatchItem(item) => self.batch.reports.push(item),
                Message::Disk {
                    id,
                    path,
                    expected,
                    stamp,
                } => self.disk_checked(id, path, expected, stamp),
                Message::Preview(path, tab) => self.show_prefix(path, *tab),
                Message::Indexed {
                    id,
                    revision,
                    syntax,
                    count,
                } => self.index_finished(id, revision, syntax, count),
                Message::Found { serial, result } => {
                    self.find
                        .complete(serial, result, &mut self.tabs[self.active])
                }
                Message::Replaced { serial, id, result } => {
                    self.find
                        .replaced(serial, id, result, &mut self.tabs[self.active]);
                }
            }
        }
        self.next_in_session();
        if self.quitting && self.pending == 0 && self.dialog.is_none() && !self.exit {
            self.quit();
        }
    }
}
