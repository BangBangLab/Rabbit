//! Observe external changes without blocking the paint thread. Apply reloads
//! only to the specific tab and revision that requested them.
use crate::app::{
    Rabbit,
    jobs::{Completion, Message, Outcome, guarded},
    model::Tab,
    view,
};
use rabbit_markdown::storage::{self, Encoding, Stamp};
use std::{
    path::PathBuf,
    time::{Duration, Instant},
};
impl Rabbit {
    pub(in crate::app) fn check_external(&mut self) {
        let Some(path) = self.tab().file.clone() else {
            return;
        };
        let tab = self.tab();
        if tab.checking || tab.saving || tab.reading.is_some() || self.exit {
            return;
        }
        let wait = Duration::from_secs(3).saturating_sub(tab.last_check.elapsed());
        if !wait.is_zero() {
            self.ctx.request_repaint_after(wait);
            return;
        }
        let id = tab.id;
        let expected = tab.stamp;
        let ctx = self.ctx.clone();
        let send = self.jobs.sender();
        let spawned = std::thread::Builder::new()
            .name("rabbit-file-watch".into())
            .spawn(move || {
                let stamp = Stamp::read(&path);
                let _ = send.send(Message::Disk {
                    id,
                    path,
                    expected,
                    stamp,
                });
                ctx.request_repaint();
            });
        let tab = self.tab_mut();
        tab.last_check = Instant::now();
        tab.checking = spawned.is_ok();
    }
    pub(in crate::app) fn reload(&mut self) {
        self.reload_as(None);
    }
    pub(in crate::app) fn reload_as(&mut self, requested: Option<Encoding>) {
        let tab = self.tab();
        if tab.saving || tab.reading.is_some() {
            return;
        }
        if requested.is_some() && tab.edit.dirty() {
            self.notice(tr!("请先保存或撤销修改，再切换读取编码。"));
            return;
        }
        let (id, revision) = (tab.id, tab.edit.revision);
        let Some(path) = tab.file.clone() else {
            return;
        };
        self.background(move || {
            let result = guarded(|| {
                let doc = storage::open_progress(&path, requested, |_| Ok(()))?;
                Ok(Box::new(Tab::from_opened(&path, doc)))
            });
            Completion::Reloaded {
                id,
                revision,
                path,
                result,
            }
        });
    }

    pub(in crate::app) fn disk_checked(
        &mut self,
        id: u64,
        path: PathBuf,
        expected: Option<Stamp>,
        stamp: Option<Stamp>,
    ) {
        if let Some(tab) = self.session.tabs_mut().iter_mut().find(|t| t.id == id) {
            tab.checking = false;
            if tab.file.as_ref() == Some(&path) && tab.stamp == expected && !tab.saving {
                tab.external = (stamp != tab.stamp).then_some(stamp);
                if tab.external.is_none() {
                    tab.dismissed = None;
                }
            }
        }
    }
    pub(in crate::app) fn reload_finished(
        &mut self,
        id: u64,
        revision: u64,
        path: PathBuf,
        result: Outcome<Box<Tab>>,
    ) {
        let Some(index) = self
            .session
            .tabs()
            .iter()
            .position(|t| t.id == id && t.file.as_ref() == Some(&path))
        else {
            return;
        };
        let old = &mut self.session.tabs_mut()[index];
        if old.edit.revision != revision || old.saving {
            self.notice(tr!("重新加载期间有新修改，已保留当前内容"));
            return;
        }
        match result {
            Err(e) => self.error(e),
            Ok(mut new) => {
                old.forget_draft();
                new.view.source = old.view.source;
                new.remote_images = old.remote_images;
                new.view.jump(new.edit.buf.floor(old.view.anchor));
                if let Some(split) = &old.split {
                    let mut panes = view::Split::new(&new.view);
                    panes.ratio = split.ratio;
                    new.split = Some(Box::new(panes));
                }
                new.edit.select(old.edit.sel.anchor, old.edit.sel.head);
                self.session.assign_id(&mut new);
                self.session.tabs_mut()[index] = *new;
                if index == self.session.active_index() {
                    self.overlays.viewer = None;
                    self.find.dismiss();
                }
                self.media.clear();
                self.notice(tr!("已重新加载磁盘上的版本"));
            }
        }
    }
}
