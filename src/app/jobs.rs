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
use std::{path::PathBuf, sync::mpsc};
mod index;

pub type Outcome<T> = std::result::Result<T, String>;
/// Only file and draft workers registered by `Jobs` return a completion.
/// Progress updates and independent reads leave both counters unchanged.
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
        .map_err(|_| tr!("处理文件时出现异常，原文档没有改变。").to_string())
        .and_then(|r| r.map_err(crate::app::i18n::error_chain))
}

/// Own the queue and account for workers at its two boundaries. Drafts run
/// one at a time, and do not display the ordinary file progress indicator.
pub(super) struct Jobs {
    sender: mpsc::Sender<Message>,
    receiver: mpsc::Receiver<Message>,
    files: usize,
    writing_draft: bool,
}

impl Jobs {
    pub(super) fn new() -> Self {
        let (sender, receiver) = mpsc::channel();
        Self {
            sender,
            receiver,
            files: 0,
            writing_draft: false,
        }
    }

    pub(super) fn sender(&self) -> mpsc::Sender<Message> {
        self.sender.clone()
    }

    pub(super) fn is_idle(&self) -> bool {
        !self.has_files() && !self.writing_draft()
    }

    pub(super) fn has_files(&self) -> bool {
        self.files != 0
    }

    pub(super) fn writing_draft(&self) -> bool {
        self.writing_draft
    }

    fn spawn(
        &self,
        ctx: &eframe::egui::Context,
        task: impl FnOnce() -> Completion + Send + 'static,
    ) -> std::io::Result<()> {
        let sender = self.sender();
        let ctx = ctx.clone();
        std::thread::Builder::new()
            .name("rabbit-file".into())
            .stack_size(24 * 1024 * 1024)
            .spawn(crate::app::i18n::worker(move || {
                let _ = sender.send(Message::Done(task()));
                ctx.request_repaint();
            }))?;
        Ok(())
    }

    fn start_file(
        &mut self,
        ctx: &eframe::egui::Context,
        task: impl FnOnce() -> Completion + Send + 'static,
    ) -> std::io::Result<()> {
        self.spawn(ctx, task)?;
        self.files += 1;
        Ok(())
    }

    pub(super) fn start_draft(
        &mut self,
        ctx: &eframe::egui::Context,
        task: impl FnOnce() -> Completion + Send + 'static,
    ) -> std::io::Result<()> {
        debug_assert!(!self.writing_draft);
        self.spawn(ctx, task)?;
        self.writing_draft = true;
        Ok(())
    }

    pub(super) fn next_message(&mut self) -> Option<Message> {
        let message = self.receiver.try_recv().ok()?;
        if let Message::Done(result) = &message {
            if matches!(result, Completion::Drafted { .. }) {
                debug_assert!(self.writing_draft);
                self.writing_draft = false;
            } else {
                debug_assert!(self.files > 0);
                self.files = self.files.saturating_sub(1);
            }
        }
        Some(message)
    }

    #[cfg(test)]
    pub(super) fn pending(&self) -> usize {
        self.files + usize::from(self.writing_draft)
    }

    #[cfg(test)]
    pub(super) fn simulate_file_start(&mut self) {
        self.files += 1;
    }
}

impl Rabbit {
    pub(super) fn background(
        &mut self,
        task: impl FnOnce() -> Completion + Send + 'static,
    ) -> bool {
        match self.jobs.start_file(&self.ctx, task) {
            Ok(()) => true,
            Err(e) => {
                self.error(msg!("无法启动后台任务。{0}", e));
                false
            }
        }
    }

    fn completed(&mut self, result: Completion) {
        match result {
            Completion::CopiedFormatted(seq, result) => self.finish_copy(seq, result),
            Completion::ParsedClipboard(location, result) => self.finish_paste(location, result),
            Completion::BatchFinished(outcome) => self.batch_done(outcome),
            Completion::VolumesFinished(outcome) => self.volumes_done(outcome),
            Completion::Localized(target, result) => self.finish_local_picture(*target, result),
            Completion::CopiedImage(result) => match result {
                Ok(image) => {
                    self.ctx.copy_image(image);
                    self.notice(tr!("已复制图片"));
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
        while let Some(msg) = self.jobs.next_message() {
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
                        .complete(serial, result, self.session.current_mut())
                }
                Message::Replaced { serial, id, result } => {
                    self.find
                        .replaced(serial, id, result, self.session.current_mut());
                }
            }
        }
        self.next_in_session();
        if self.quitting && self.jobs.is_idle() && self.overlays.dialog.is_none() && !self.exit {
            self.quit();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_and_draft_completion_do_not_finish_an_open_file_job() {
        let mut jobs = Jobs::new();
        jobs.simulate_file_start();
        jobs.writing_draft = true;
        let sender = jobs.sender();
        sender.send(Message::BatchStarted(1)).unwrap();
        sender
            .send(Message::Done(Completion::Drafted {
                id: 1,
                revision: 2,
                stamp: None,
                result: Err("disk full".into()),
            }))
            .unwrap();
        sender
            .send(Message::Done(Completion::BatchFinished(Ok(()))))
            .unwrap();

        assert!(matches!(
            jobs.next_message(),
            Some(Message::BatchStarted(1))
        ));
        assert_eq!(jobs.pending(), 2);
        assert!(matches!(
            jobs.next_message(),
            Some(Message::Done(Completion::Drafted { .. }))
        ));
        assert!(!jobs.writing_draft() && jobs.has_files());
        assert!(matches!(
            jobs.next_message(),
            Some(Message::Done(Completion::BatchFinished(_)))
        ));
        assert!(jobs.is_idle());
    }
}
