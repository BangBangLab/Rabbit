//! Desktop-only update controller. No job blocks startup or forces an exit.
//! The sole automatic notification is a dot on the settings icon.
mod daily;
mod download;
mod gitee;
mod github;
mod panel;
mod release;
mod transport;

use super::{Dialog, Rabbit};
use daily::Report;
use download::{Progress, Ready};
use eframe::egui::Context;
use semver::Version;
use std::sync::{Arc, atomic::Ordering, mpsc};

fn current() -> Version {
    Version::parse(env!("CARGO_PKG_VERSION")).expect("Cargo package version")
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Task {
    Check { manual: bool },
    Download,
    Verify,
}
enum Outcome {
    Checked(Report),
    Staged(Ready),
    Verified(Ready),
}
struct Work {
    task: Task,
    progress: Arc<Progress>,
    result: mpsc::Receiver<Result<Outcome, String>>,
}
impl Drop for Work {
    fn drop(&mut self) {
        self.progress.cancel.store(true, Ordering::Release);
    }
}

#[derive(Default)]
pub(super) struct Updates {
    report: Report,
    work: Option<Work>,
    ready: Option<Ready>,
    problem: Option<String>,
}

impl Updates {
    #[cfg(test)]
    pub(super) fn sample(&mut self, version: &str) {
        self.report = Report {
            version: Some(Version::parse(version).unwrap()),
            error: None,
        };
    }
    fn newer(&self) -> Option<Version> {
        self.report
            .version
            .as_ref()
            .filter(|v| **v > current())
            .cloned()
    }
    fn task(&self) -> Option<Task> {
        self.work.as_ref().map(|w| w.task)
    }

    fn start(
        &mut self,
        ctx: &Context,
        task: Task,
        run: impl FnOnce(&Progress) -> anyhow::Result<Outcome> + Send + 'static,
    ) {
        if self.work.is_some() {
            return;
        }
        let (sender, result) = mpsc::channel();
        let progress = Arc::new(Progress::default());
        let worker = progress.clone();
        let ctx = ctx.clone();
        let spawned = std::thread::Builder::new()
            .name("rabbit-updates".into())
            .spawn(move || {
                let outcome =
                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(&worker)))
                        .map_err(|_| "更新任务已中断，请稍后再试。".to_string())
                        .and_then(|r| r.map_err(|e| e.to_string()));
                let _ = sender.send(outcome);
                ctx.request_repaint();
            });
        if spawned.is_ok() {
            self.work = Some(Work {
                task,
                progress,
                result,
            });
            self.problem = None;
        } else {
            self.problem = Some("无法启动更新任务。".into());
        }
    }
    fn check(&mut self, ctx: &Context, manual: bool) {
        self.start(ctx, Task::Check { manual }, move |progress| {
            progress.active()?;
            Ok(Outcome::Checked(daily::check(manual)))
        });
    }
    fn download(&mut self, ctx: &Context) {
        if let Some(version) = self.newer() {
            self.start(ctx, Task::Download, move |progress| {
                download::fetch(&version, progress).map(Outcome::Staged)
            });
        }
    }
    fn prepare_install(&mut self, ctx: &Context) {
        if let Some(ready) = self.ready.clone() {
            self.start(ctx, Task::Verify, move |progress| {
                ready.verify(progress)?;
                Ok(Outcome::Verified(ready))
            });
        }
    }
    fn cancel(&self) {
        if let Some(work) = &self.work {
            work.progress.cancel.store(true, Ordering::Release);
        }
    }

    /// Return a freshly verified installer only for the explicit install job.
    fn poll(&mut self) -> Option<Ready> {
        let work = self.work.as_ref()?;
        let result = match work.result.try_recv() {
            Ok(result) => result,
            Err(mpsc::TryRecvError::Empty) => return None,
            Err(mpsc::TryRecvError::Disconnected) => Err("更新任务已停止。".to_string()),
        };
        let work = self.work.take().unwrap();
        if work.progress.cancel.load(Ordering::Acquire) {
            return None;
        }
        match result {
            Ok(Outcome::Checked(report)) => {
                if report.version != self.report.version {
                    self.ready = None;
                }
                self.report = report;
            }
            Ok(Outcome::Staged(ready)) => self.ready = Some(ready),
            Ok(Outcome::Verified(ready)) => return Some(ready),
            Err(e) => {
                if work.task == Task::Verify {
                    self.ready = None;
                }
                self.problem = Some(e);
            }
        }
        None
    }
}

impl Rabbit {
    pub(super) fn update_dot(&self) -> bool {
        self.prefs.check_updates
            && self.updates.newer().is_some_and(|version| {
                self.prefs.ignored_update.as_deref() != Some(version.to_string().as_str())
            })
    }
    pub(super) fn start_update_check(&mut self) {
        if self.interactive && self.prefs.check_updates {
            self.updates.check(&self.ctx, false);
        }
    }
    fn can_install(&self) -> bool {
        self.pending == 0
            && !self.quitting
            && !self.exit
            && self
                .tabs
                .iter()
                .all(|t| !t.edit.dirty() && !t.saving && t.reading.is_none())
    }
    pub(super) fn poll_updates(&mut self) {
        if let Some(ready) = self.updates.poll()
            && self.interactive
            && matches!(self.dialog, Some(Dialog::Updates))
            && self.can_install()
        {
            match download::launch(&ready) {
                Ok(()) => {
                    self.dialog = None;
                    self.quit();
                }
                Err(e) => self.updates.problem = Some(e.to_string()),
            }
        }
    }
}

#[cfg(test)]
mod tests;
