//! Compare the open document with disk without committing either one.
//! Both expensive phases run on a cancellable worker with immutable inputs.
use super::{
    Dialog, Rabbit, Tab,
    jobs::{Outcome, guarded},
    theme::*,
};
use anyhow::{Result, ensure};
use eframe::egui::*;
use rabbit_markdown::{
    merge::{Choice, Comparison, Prepared},
    storage::{self, Encoding, Stamp},
};
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::Duration,
};

mod detail;
mod panel;
mod state;
use panel::Action;

struct Review {
    diff: Arc<Comparison>,
    stamp: Stamp,
    encoding: Encoding,
    newline: &'static str,
    choices: Vec<Choice>,
    active: usize,
    scroll_to_item: bool,
    page: usize,
    manual: Vec<Option<String>>,
    focus_manual: bool,
    confirm_cancel: bool,
}

enum Computed {
    Compared(Review),
    Applied(Prepared),
}

pub(super) struct Panel {
    id: u64,
    revision: u64,
    path: PathBuf,
    stamp: Stamp,
    head: usize,
    original_encoding: Encoding,
    worker: Option<mpsc::Receiver<Outcome<Computed>>>,
    cancel: Arc<AtomicBool>,
    data: Option<Review>,
    warning: Option<String>,
}

impl Drop for Panel {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}

impl Panel {
    pub(super) fn reviewing(&self) -> bool {
        self.data.is_some() && self.worker.is_none()
    }
    fn run(
        &mut self,
        ctx: Context,
        task: impl FnOnce(&AtomicBool) -> Result<Computed> + Send + 'static,
    ) -> Result<()> {
        let (tx, rx) = mpsc::channel();
        let cancelled = self.cancel.clone();
        std::thread::Builder::new()
            .name("rabbit-compare".into())
            .spawn(crate::app::i18n::worker(move || {
                let result = guarded(|| task(&cancelled));
                if tx.send(result).is_ok() {
                    ctx.request_repaint();
                }
            }))?;
        self.worker = Some(rx);
        Ok(())
    }
    fn new(ctx: &Context, tab: &Tab) -> Result<Self> {
        ensure!(
            !tab.saving && tab.reading.is_none(),
            tr!("请等待读写完成再比较。")
        );
        let Some((path, stamp)) = tab.file.clone().zip(tab.stamp) else {
            anyhow::bail!(tr!("请先在本机保存文稿。"));
        };
        let Some(base) = tab.edit.saved_snapshot() else {
            anyhow::bail!(tr!("找不到上次保存的版本。"))
        };
        let mut panel = Self {
            id: tab.id,
            revision: tab.edit.revision,
            path: path.clone(),
            stamp,
            head: tab.edit.sel.head,
            original_encoding: tab.encoding,
            worker: None,
            cancel: Default::default(),
            data: None,
            warning: None,
        };
        let mine = tab.edit.buf.clone();
        let encoding = tab.encoding;
        panel.run(ctx.clone(), move |cancel| {
            let opening = |requested| {
                storage::open_progress(&path, requested, |_| {
                    if cancel.load(Ordering::Relaxed) {
                        return Err(std::io::ErrorKind::Interrupted.into());
                    }
                    Ok(())
                })
            };
            let hint = matches!(
                encoding,
                Encoding::Utf16BeRaw | Encoding::Utf16LeRaw | Encoding::Gb18030
            )
            .then_some(encoding);
            let disk = match opening(hint) {
                Err(_) if hint.is_some() && !cancel.load(Ordering::Relaxed) => opening(None)?,
                other => other?,
            };
            let diff = Comparison::analyze(&base, &mine, &disk.buffer, cancel)?;
            ensure!(
                Stamp::read(&path) == Some(disk.stamp),
                tr!("比较时磁盘上的文稿发生了变化，请重新比较。")
            );
            Ok(Computed::Compared(Review::new(diff, disk)))
        })?;
        Ok(panel)
    }

    fn apply(&mut self, ctx: &Context) -> Result<()> {
        let data = self.data.as_ref().unwrap();
        let diff = data.diff.clone();
        let choices = data.decisions();
        let (head, path, stamp, newline) = (self.head, self.path.clone(), data.stamp, data.newline);
        self.warning = None;
        self.run(ctx.clone(), move |cancel| {
            let result = diff.prepare(&choices, head, newline, cancel)?;
            ensure!(
                Stamp::read(&path) == Some(stamp),
                tr!("磁盘版本又有变化，已保留原文稿。请重新比较。")
            );
            Ok(Computed::Applied(result))
        })
    }
    fn current(&self, tab: &Tab) -> bool {
        tab.id == self.id
            && tab.edit.revision == self.revision
            && tab.file.as_ref() == Some(&self.path)
            && tab.stamp == Some(self.stamp)
            && !tab.saving
            && tab.reading.is_none()
    }
}

impl Rabbit {
    pub(super) fn compare(&mut self) {
        self.quitting = false;
        self.find.dismiss();
        match Panel::new(&self.ctx, self.tab()) {
            Ok(panel) => self.overlays.dialog = Some(Dialog::Review(Box::new(panel))),
            Err(e) => self.error(e.to_string()),
        }
    }
    fn commit_review(&mut self, review: &Review, result: Prepared) {
        let tab = self.tab_mut();
        let revision = tab.edit.revision;
        if !tab.edit.accept_merge(result, review.newline) {
            self.error(tr!("文稿在比较后发生了变化，请重新比较。"));
            return;
        }
        tab.encoding = review.encoding;
        tab.stamp = Some(review.stamp);
        tab.external = None;
        tab.dismissed = None;
        tab.pending_fragment = None;
        let changed = tab.edit.revision != revision;
        if changed {
            tab.view.caret_changed();
            tab.view.invalidate();
            if let Some(split) = &mut tab.split {
                split.invalidate();
            }
            tab.changed();
        }
        let dirty = tab.edit.dirty();
        if dirty {
            // A draft made against the old stamp must be refreshed even if
            // the chosen result consists entirely of the original local text.
            tab.protected = None;
            tab.dirty_since = std::time::Instant::now() - Duration::from_secs(3);
        } else {
            tab.forget_draft();
        }
        self.media.clear();
        self.persist();
        self.notice(match (changed, dirty) {
            (true, true) => tr!("已合并到编辑器。按 Ctrl + S 保存，Ctrl + Z 撤销。"),
            (true, false) => tr!("已采用磁盘版本，可按 Ctrl + Z 找回原来的编辑内容。"),
            (false, true) => tr!("已保留当前编辑。按 Ctrl + S 写入磁盘。"),
            (false, false) => tr!("当前文稿与磁盘版本一致。"),
        });
    }
    pub(super) fn show_review(&mut self, t: Palette) {
        let Some(Dialog::Review(mut panel)) = self.overlays.dialog.take() else {
            return;
        };
        if !panel.current(self.tab()) {
            self.notice(tr!("文稿已经变化，请重新比较。"));
            return;
        }
        if let Some(rx) = &panel.worker {
            match rx.try_recv() {
                Ok(Ok(Computed::Compared(review))) => {
                    panel.data = Some(review);
                    panel.worker = None;
                }
                Ok(Ok(Computed::Applied(result))) => {
                    self.commit_review(panel.data.as_ref().unwrap(), result);
                    return;
                }
                Ok(Err(error)) if panel.data.is_some() => {
                    panel.warning = Some(error);
                    panel.worker = None;
                }
                Ok(Err(error)) => {
                    self.error(error);
                    return;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.error(tr!("比较未能完成，原文稿仍在编辑器中。"));
                    return;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    self.ctx.request_repaint_after(Duration::from_millis(120))
                }
            }
        }
        match panel.draw(&self.ctx, t) {
            Action::Cancel => return,
            Action::Apply => {
                if let Err(e) = panel.apply(&self.ctx) {
                    panel.warning = Some(e.to_string());
                }
            }
            Action::Stay => (),
        }
        self.overlays.dialog = Some(Dialog::Review(panel));
    }
}
