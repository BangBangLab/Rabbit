//! Desktop-only update controller. Only an explicit update action can restart.
//! The sole automatic notification is a dot on the settings icon.
mod channel;
mod daily;
mod download;
mod gitee;
mod github;
mod install;
pub(crate) use install::{Startup, startup};
mod panel;
mod release;
mod transport;

use super::{Dialog, Rabbit};
use channel::Channel;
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
    Verified(install::Pending),
}
struct Work {
    task: Task,
    progress: Arc<Progress>,
    speed: download::Speed,
    result: mpsc::Receiver<Result<Outcome, String>>,
}
impl Drop for Work {
    fn drop(&mut self) {
        self.progress.cancel.store(true, Ordering::Release);
    }
}

#[derive(Default)]
pub(super) struct Updates {
    channel: Channel,
    report: Report,
    work: Option<Work>,
    ready: Option<Ready>,
    problem: Option<String>,
    restart: bool,
    exit_handoff: Option<install::Pending>,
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
        if self.store_managed() || self.work.is_some() {
            return;
        }
        let (sender, result) = mpsc::channel();
        let progress = Arc::new(Progress::default());
        let worker = progress.clone();
        let ctx = ctx.clone();
        let spawned = std::thread::Builder::new()
            .name("rabbit-updates".into())
            // Cached update errors are translated when the panel opens, even
            // if the user picked another UI language since the daily check.
            .spawn(move || {
                let outcome =
                    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(&worker)))
                        .map_err(|_| tr!("更新任务已中断，请稍后再试。").to_string())
                        .and_then(|r| r.map_err(|e| e.to_string()));
                let _ = sender.send(outcome);
                ctx.request_repaint();
            });
        if spawned.is_ok() {
            self.work = Some(Work {
                task,
                progress,
                speed: Default::default(),
                result,
            });
            self.problem = None;
        } else {
            self.restart = false;
            self.problem = Some("无法启动更新任务。".into());
        }
    }
    fn check(&mut self, ctx: &Context, manual: bool) {
        self.start(ctx, Task::Check { manual }, move |progress| {
            progress.active()?;
            Ok(Outcome::Checked(daily::check(manual)))
        });
    }
    fn download(&mut self, ctx: &Context, restart: bool) {
        if let Some(version) = self.newer() {
            self.restart = restart;
            self.start(ctx, Task::Download, move |progress| {
                download::fetch(&version, progress).map(Outcome::Staged)
            });
        }
    }
    fn prepare_install(&mut self, ctx: &Context, workspace: super::resume::Snapshot) {
        if let (Some(ready), Some(version)) = (self.ready.clone(), self.newer()) {
            self.start(ctx, Task::Verify, move |progress| {
                install::prepare(ready, version.to_string(), workspace, progress)
                    .map(Outcome::Verified)
            });
        }
    }
    pub(super) fn finish_exit(&mut self) {
        if let Some(pending) = self.exit_handoff.take() {
            let _ = pending.commit();
        }
    }
    pub(super) fn awaiting_drafts(&self) -> bool {
        self.restart && self.ready.is_some() && self.work.is_none()
    }
    fn cancel(&mut self) {
        self.restart = false;
        if let Some(work) = &self.work {
            work.progress.cancel.store(true, Ordering::Release);
        }
    }

    /// Return a freshly verified installer only for the explicit install job.
    fn poll(&mut self) -> Option<install::Pending> {
        let work = self.work.as_mut()?;
        if work.task == Task::Download {
            work.speed.observe(
                work.progress.received.load(Ordering::Acquire),
                std::time::Instant::now(),
            );
        }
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
            Ok(Outcome::Verified(pending)) => return Some(pending),
            Err(e) => {
                self.restart = false;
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
        !self.updates.store_managed()
            && self.prefs.check_updates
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
        self.jobs.is_idle()
            && self.loading.is_empty()
            && !self.quitting
            && !self.exit
            && !self.find.replacing
            && self.packing.is_none()
            && self.batch.running.is_none()
            && self.volumes.running.is_none()
            && self.session.tabs().iter().all(|t| {
                !t.saving
                    && !t.writing
                    && t.reading.is_none()
                    && (!t.edit.dirty()
                        || self.prefs.recovery
                            && t.draft.is_some()
                            && !t.draft_failed
                            && t.protected == Some(t.edit.revision))
            })
    }

    pub(super) fn poll_updates(&mut self) {
        let was_busy = self.updates.work.is_some();
        let handoff = self.updates.poll();
        if was_busy && self.updates.work.is_none() {
            self.ctx.request_repaint();
        }
        if !self.interactive || !self.updates.restart || self.exit || self.quitting {
            return;
        }
        if let Some(pending) = handoff {
            self.updates.restart = false;
            if self.can_install() && matches!(self.overlays.dialog, Some(Dialog::Updates)) {
                // Only this shutdown path may retain already protected edits.
                // Normal File > Quit continues to prompt for every dirty tab.
                self.updates.exit_handoff = Some(pending);
                self.prepare_exit();
                self.overlays.dialog = None;
                self.exit = true;
                self.ctx
                    .send_viewport_cmd(eframe::egui::ViewportCommand::Close);
            } else {
                self.updates.problem = Some("工作区已变化，请重新确认安装。".into());
            }
            return;
        }
        if self.updates.work.is_some() || self.updates.ready.is_none() {
            return;
        }
        if self
            .session
            .tabs()
            .iter()
            .any(|t| t.edit.dirty() && (!self.prefs.recovery || t.draft_failed))
        {
            self.updates.restart = false;
            self.notice(tr!("已暂停更新，请先保存文稿。"));
            return;
        }
        // Background downloads may finish during a different modal operation.
        if !self.can_install()
            || !(matches!(self.overlays.dialog, Some(Dialog::Updates))
                || self.input_target() == super::input::Target::Editor)
        {
            return;
        }
        self.overlays.dialog = Some(Dialog::Updates);
        match self.restart_snapshot() {
            Ok(snapshot) => self.updates.prepare_install(&self.ctx, snapshot),
            Err(error) => {
                self.updates.restart = false;
                self.updates.problem = Some(error.to_string());
            }
        }
    }
}

#[cfg(test)]
mod tests;
