//! Confirm a portable Markdown export. Scan privately while the dialog is
//! visible, then transfer ownership of the frozen plan to the save worker.
mod panel;
use super::{
    Dialog, Rabbit,
    jobs::{Completion, Outcome, guarded},
    theme::Palette,
};
use anyhow::{Result, ensure};
use panel::Action;
use rabbit_markdown::{
    assets::bundle::{Plan, Step},
    storage::Stamp,
};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex, mpsc},
    time::Duration,
};

#[derive(Clone)]
pub(super) struct Progress(Arc<Mutex<Option<Step>>>);
impl Progress {
    fn new() -> Self {
        Self(Arc::new(Mutex::new(Some(Step::Scanning(0, 0)))))
    }
    pub(super) fn cancel(&self) {
        let mut step = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if *step != Some(Step::Publishing) {
            *step = None;
        }
    }
    fn set(&self, step: Step) -> Result<()> {
        let mut state = self.0.lock().unwrap_or_else(|e| e.into_inner());
        ensure!(state.is_some(), tr!("已取消打包。"));
        *state = Some(step);
        Ok(())
    }
    fn state(&self) -> Option<Step> {
        *self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
    pub(super) fn cancellable(&self) -> bool {
        !matches!(self.state(), None | Some(Step::Publishing))
    }
    pub(super) fn label(&self) -> String {
        match self.state() {
            Some(Step::Scanning(_, _)) => tr!("正在查找配图…").into(),
            Some(Step::Checking(i, n)) => msg!("核对配图 {0}/{1}", i, n),
            Some(Step::Writing(n, total)) => {
                msg!(
                    "打包 {0}%",
                    format_args!("{:.0}", 100. * n as f64 / total.max(1) as f64)
                )
            }
            Some(Step::Publishing) => tr!("正在写入 ZIP…").into(),
            None => tr!("正在取消…").into(),
        }
    }
}

pub(super) struct Panel {
    scan: mpsc::Receiver<Outcome<Plan>>,
    progress: Progress,
    plan: Option<Plan>,
    directory: Option<PathBuf>,
}
impl Drop for Panel {
    fn drop(&mut self) {
        self.progress.cancel();
    }
}
impl Panel {
    #[cfg(test)]
    pub(super) fn ready(&self) -> bool {
        self.plan.is_some()
    }
    #[cfg(test)]
    pub(super) fn included(&self) -> usize {
        self.plan.as_ref().unwrap().count()
    }
    fn choose_path(&self, dialog: rfd::FileDialog) -> Option<PathBuf> {
        let name = PathBuf::from(self.plan.as_ref()?.document()).with_extension("zip");
        let mut dialog = dialog
            .set_title(tr!("打包 Markdown 与配图"))
            .add_filter(tr!("ZIP 压缩文件"), &["zip"])
            .set_file_name(name.to_string_lossy().as_ref());
        if let Some(dir) = &self.directory {
            dialog = dialog.set_directory(dir);
        }
        let mut path = dialog.save_file()?;
        if path.extension().is_none() {
            path.set_extension("zip");
        }
        Some(path)
    }
}
impl Rabbit {
    pub(super) fn open_bundle(&mut self) {
        if self.packing.is_some() {
            self.notice(tr!("正在打包，可从底栏查看进度或取消。"));
            return;
        }
        let tab = self.tab();
        if tab.reading.is_some() || !tab.edit.buf.writable() {
            self.notice(tr!("请在文稿完整读取后再打包。"));
            return;
        }
        let (buf, images, name) = (tab.edit.buf.clone(), tab.images.clone(), tab.template("md"));
        let directory = tab.output_directory().map(ToOwned::to_owned);
        let (send, scan) = mpsc::channel();
        let progress = Progress::new();
        let observer = progress.clone();
        let ctx = self.ctx.clone();
        match std::thread::Builder::new()
            .name("rabbit-pictures".into())
            .stack_size(8 * 1024 * 1024)
            .spawn(crate::app::i18n::worker(move || {
                let result =
                    guarded(|| Plan::inspect(buf, images, &name, |step| observer.set(step)));
                if send.send(result).is_ok() {
                    ctx.request_repaint();
                }
            })) {
            Ok(_) => {
                self.find.dismiss();
                self.overlays.dialog = Some(Dialog::Bundle(Box::new(Panel {
                    scan,
                    progress,
                    plan: None,
                    directory,
                })));
            }
            Err(e) => self.error(msg!("无法启动配图检查。{0}", e)),
        }
    }
    pub(super) fn show_bundle(&mut self, mut panel: Box<Panel>, t: Palette) {
        if panel.plan.is_none() {
            match panel.scan.try_recv() {
                Ok(Ok(plan)) => panel.plan = Some(plan),
                Ok(Err(e)) => {
                    self.error(e);
                    return;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.error(tr!("配图检查中断，请重新打包。"));
                    return;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    self.ctx.request_repaint_after(Duration::from_millis(100))
                }
            }
        }
        match panel.draw(&self.ctx, &mut self.media, t) {
            Action::Cancel => return,
            Action::Export if self.interactive => {
                if let Some(path) = panel.choose_path(self.file_dialog()) {
                    let plan = panel.plan.take().unwrap();
                    self.write_bundle(plan, path);
                    return;
                }
            }
            _ => (),
        }
        self.overlays.dialog = Some(Dialog::Bundle(panel));
    }
    pub(super) fn write_bundle(&mut self, plan: Plan, path: PathBuf) {
        let expected = Stamp::read(&path);
        let progress = Progress::new();
        let task = progress.clone();
        if self.background(move || {
            let result = guarded(|| {
                plan.write(&path, expected, |step| task.set(step))?;
                let left = plan.items().len() - plan.count();
                let mut notes = vec![msg!("已包含 {0} 张配图", plan.count())];
                if left != 0 {
                    notes.push(msg!("{0} 个地址仅保留在原文中。", left));
                }
                Ok(notes)
            });
            Completion::Bundled(path, result)
        }) {
            self.packing = Some(progress);
        }
    }
    pub(super) fn bundle_finished(&mut self, path: PathBuf, result: Outcome<Vec<String>>) {
        let cancelled = self.packing.take().is_some_and(|p| p.state().is_none());
        if cancelled && result.is_err() {
            self.notice(tr!("已取消打包，原文件保持不变。"));
        } else {
            self.export_finished(path, result);
        }
    }
}
