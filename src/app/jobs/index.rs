//! Idle-time syntax and character count jobs. Never commit a stale index.
use super::{Message, Rabbit, Tab};
use rabbit_markdown::syntax::Structure;
use std::{
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::Duration,
};
impl Tab {
    pub fn schedule_index(&mut self, ctx: &eframe::egui::Context, sender: &mpsc::Sender<Message>) {
        let revision = self.edit.revision;
        let large = self.edit.buf.len() > 4 * 1024 * 1024;
        if self.reading.is_some()
            || self.pending_index.is_some()
            || (self.edit.indexed_full && (large || self.count.is_some_and(|(r, _)| r == revision)))
        {
            return;
        }
        if revision > 0 && self.dirty_since.elapsed() < Duration::from_millis(480) {
            ctx.request_repaint_after(Duration::from_millis(500));
            return;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        self.pending_index = Some((revision, cancel.clone()));
        let buf = self.edit.buf.clone();
        let id = self.id;
        let want = !self.edit.indexed_full;
        if want {
            self.edit.begin_scan();
        }
        let sender = sender.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let syntax = want
                .then(|| Structure::scan_until(&buf, buf.len(), || cancel.load(Ordering::Relaxed)));
            if cancel.load(Ordering::Relaxed) {
                return;
            }
            let count = (!large).then(|| {
                let mut count = 0;
                let _ = buf.visit(0..buf.len(), |b| {
                    count += b
                        .iter()
                        .filter(|&&c| c & 0xc0 != 0x80 && !c.is_ascii_whitespace())
                        .count();
                    Ok(())
                });
                count
            });
            let _ = sender.send(Message::Indexed {
                id,
                revision,
                syntax,
                count,
            });
            ctx.request_repaint();
        });
    }
}
impl Rabbit {
    pub(super) fn index_finished(
        &mut self,
        id: u64,
        revision: u64,
        syntax: Option<Structure>,
        count: Option<usize>,
    ) {
        if let Some(tab) = self.session.tabs_mut().iter_mut().find(|t| {
            t.id == id
                && t.pending_index
                    .as_ref()
                    .is_some_and(|(v, _)| *v == revision)
        }) {
            if let Some(s) = syntax
                && tab.edit.install_scan(revision, s)
            {
                tab.view.invalidate();
                if let Some(split) = &mut tab.split {
                    split.invalidate();
                }
            }
            if tab.edit.revision == revision {
                tab.count = count.map(|c| (revision, c));
            }
            tab.pending_index = None;
        }
        if id == self.tab().id && self.tab().edit.indexed_full {
            self.finish_fragment();
        }
    }
}
