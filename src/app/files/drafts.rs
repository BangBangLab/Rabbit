//! Recovery slots have a separate lifetime from the file and its view.
use crate::app::{
    Rabbit,
    jobs::{Completion, Outcome, guarded},
    model::Tab,
};
use rabbit_markdown::{recovery::Draft, storage::Stamp};
use std::time::{Duration, Instant};
impl Rabbit {
    pub(in crate::app) fn restore_drafts(&mut self) {
        let Some(root) = self.draft_dir.clone() else {
            return;
        };
        if !root.is_dir() {
            return;
        }
        self.background(move || {
            Completion::Recovered(guarded(|| {
                let mut tabs = vec![];
                let mut warnings = vec![];
                for draft in Draft::discover(&root)? {
                    let path = draft.path();
                    match guarded(|| {
                        let data = draft.read()?;
                        let conflict = data.conflict;
                        Ok((Tab::recover(data)?, conflict))
                    }) {
                        Ok((tab, conflict)) => {
                            if conflict {
                                warnings.push(format!(
                                    "「{}」磁盘版本已变化。已将暂存内容作为独立文档打开。",
                                    tab.title
                                ));
                            }
                            tabs.push(tab);
                        }
                        Err(e) => warnings.push(format!("{e}\n恢复记录保留在 {}", path.display())),
                    }
                }
                Ok((tabs, warnings))
            }))
        });
    }
    pub(in crate::app) fn protect_drafts(&mut self) {
        let Some(root) = self.draft_dir.clone() else {
            return;
        };
        let mut next = None;
        let mut warning = None;
        for tab in self.session.tabs_mut() {
            if !tab.edit.dirty() {
                if tab.draft.is_some() {
                    tab.forget_draft();
                }
                continue;
            }
            if !self.prefs.recovery
                || self.quitting
                || tab.writing
                || tab.saving
                || !tab.edit.buf.writable()
                || tab.protected == Some(tab.edit.revision)
            {
                continue;
            }
            let rest = Duration::from_secs(2).saturating_sub(tab.dirty_since.elapsed());
            let max = Duration::from_secs(15).saturating_sub(tab.last_attempt.elapsed());
            let wait = if tab.draft_failed {
                max
            } else if self.updates.awaiting_drafts() {
                Duration::ZERO
            } else {
                rest.min(max)
            };
            if !wait.is_zero() {
                self.ctx.request_repaint_after(wait);
                continue;
            }
            if self.jobs.writing_draft() {
                continue;
            }
            tab.last_attempt = Instant::now();
            let slot = match tab
                .draft
                .clone()
                .map(Ok)
                .unwrap_or_else(|| Draft::create(&root))
            {
                Ok(draft) => draft,
                Err(e) => {
                    if !tab.draft_failed {
                        warning = Some(format!("无法自动暂存，请手动保存。{e}"));
                    }
                    tab.draft_failed = true;
                    self.ctx.request_repaint_after(Duration::from_secs(15));
                    continue;
                }
            };
            tab.draft = Some(slot.clone());
            tab.writing = true;
            let (id, revision) = (tab.id, tab.edit.revision);
            let buf = tab.edit.buf.clone();
            let info = tab.recovery_info();
            let base = tab.edit.saved_snapshot();
            let images = tab.images.clone();
            let stamp = tab.stamp;
            next = Some((id, move || {
                let result = guarded(|| slot.write_with_images(info, &buf, base.as_ref(), &images));
                Completion::Drafted {
                    id,
                    revision,
                    stamp,
                    result,
                }
            }));
            break;
        }
        if let Some(msg) = warning {
            self.notice(msg);
        }
        if let Some((id, task)) = next
            && let Err(e) = self.jobs.start_draft(&self.ctx, task)
        {
            self.error(format!("无法启动后台任务。{e}"));
            if let Some(tab) = self.session.tabs_mut().iter_mut().find(|t| t.id == id) {
                tab.writing = false;
                tab.draft_failed = true;
            }
        }
    }
    pub(in crate::app) fn recovered(&mut self, result: Outcome<(Vec<Tab>, Vec<String>)>) {
        match result {
            Err(e) => self.error(e),
            Ok((tabs, warnings)) => {
                let n = tabs.len();
                for mut tab in tabs {
                    if let Some(p) = &tab.file
                        && self
                            .session
                            .tabs()
                            .iter()
                            .any(|t| t.file.as_ref() == Some(p))
                    {
                        tab.file = None;
                        tab.stamp = None;
                    }
                    self.add_tab(tab);
                }
                if n > 0 {
                    self.notice(format!("已从上次编辑恢复 {n} 份文档，请核对后保存"));
                }
                if !warnings.is_empty() {
                    self.error(warnings.join("\n\n"));
                }
            }
        }
    }
    pub(in crate::app) fn drafted(
        &mut self,
        id: u64,
        revision: u64,
        stamp: Option<Stamp>,
        result: Outcome<()>,
    ) {
        if let Some(tab) = self.session.tabs_mut().iter_mut().find(|t| t.id == id) {
            tab.writing = false;
            if tab.draft.is_none() || tab.stamp != stamp {
                return;
            }
            let failed = tab.draft_failed;
            tab.draft_failed = result.is_err();
            if let Err(msg) = result {
                if !failed {
                    self.notice(format!("自动暂存失败，请手动保存。{msg}"));
                }
            } else {
                tab.protected = Some(revision);
            }
        }
    }
}
