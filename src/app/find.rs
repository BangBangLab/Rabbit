use super::{
    jobs::{Message, Outcome, guarded},
    model::Tab,
};
use eframe::egui::Context;
mod bar;
use rabbit_markdown::{
    edit::{Editor, PreparedEdits},
    search::{self, Matches},
};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
    mpsc,
};

#[derive(Default)]
pub struct Find {
    pub visible: bool,
    pub results: Matches,
    pub notice: Option<String>,
    replace: bool,
    line: bool,
    focus: bool,
    options: search::Options,
    error: Option<String>,
    query: String,
    replacement: String,
    number: String,
    index: usize,
    serial: u64,
    running: Option<Arc<AtomicBool>>,
    pub(super) replacing: bool,
    resume: Option<bool>,
    scheduled: Option<(u64, u64, String, search::Options)>,
    remembered: bool,
}
impl Find {
    pub fn open(&mut self, editor: &Editor, replace: bool, line: bool) {
        let newly_opened = !self.visible;
        self.dismiss();
        if newly_opened {
            self.remembered = false;
        }
        self.visible = true;
        self.replace = replace;
        self.line = line;
        self.focus = true;
        if newly_opened && !editor.sel.empty() && editor.sel.range().len() < 256 {
            let s = editor.selected();
            if !s.contains('\n') {
                self.query = if self.options.regex {
                    regex::escape(&s)
                } else {
                    s
                };
            }
        }
        if line {
            self.number.clear();
        }
        self.scheduled = None;
    }
    pub fn repeat(&mut self, editor: &Editor, backward: bool) {
        if self.query.is_empty() {
            self.open(editor, false, false);
        } else {
            self.visible = true;
            self.open(editor, false, false);
            self.remembered = false;
            self.resume = Some(backward);
        }
    }
    fn cancel(&mut self) {
        if let Some(stop) = self.running.take() {
            stop.store(true, Ordering::Relaxed);
        }
        self.replacing = false;
        self.serial += 1;
    }
    pub fn dismiss(&mut self) {
        self.visible = false;
        self.cancel();
        self.resume = None;
        self.results = Matches::default();
        self.scheduled = None;
    }
    pub fn complete(&mut self, serial: u64, result: Outcome<Matches>, tab: &mut Tab) {
        if serial != self.serial || !self.visible {
            return;
        }
        self.running = None;
        if !self
            .scheduled
            .as_ref()
            .is_some_and(|(id, rev, _, _)| *id == tab.id && *rev == tab.edit.revision)
        {
            return;
        }
        match result {
            Ok(results) => {
                self.results = results;
                let ranges = &self.results.ranges;
                let start = tab.edit.sel.range().start;
                self.index = ranges.partition_point(|r| r.start < start);
                match self.resume.take() {
                    Some(true) => {
                        self.index = self
                            .index
                            .checked_sub(1)
                            .unwrap_or_else(|| ranges.len().saturating_sub(1))
                    }
                    Some(false) if ranges.get(self.index) == Some(&tab.edit.sel.range()) => {
                        self.index += 1
                    }
                    _ => {}
                }
                if self.index >= self.results.ranges.len() {
                    self.index = 0;
                }
                self.goto(tab);
            }
            Err(e) => self.error = Some(e),
        }
    }
    fn goto(&mut self, tab: &mut Tab) {
        if let Some(range) = self.results.ranges.get(self.index) {
            if !self.remembered {
                tab.view.remember(&mut tab.edit);
                self.remembered = true;
            }
            tab.view.go_to(&mut tab.edit, range.clone());
        }
    }
    fn schedule(&mut self, ctx: &Context, tab: &mut Tab, sender: &mpsc::Sender<Message>) {
        let spec = (tab.id, tab.edit.revision, self.query.clone(), self.options);
        if self.scheduled.as_ref() == Some(&spec) {
            return;
        }
        self.scheduled = Some(spec);
        self.error = None;
        self.results = Matches::default();
        self.index = 0;
        self.cancel();
        if self.query.is_empty() {
            return;
        }
        let (buf, query, options, serial) = (
            tab.edit.buf.clone(),
            self.query.clone(),
            self.options,
            self.serial,
        );
        if buf.len() <= 384 * 1024 && !options.regex {
            self.complete(
                serial,
                guarded(|| search::find_with(&buf, &query, options, || false)),
                tab,
            );
            return;
        }
        let stop = Arc::new(AtomicBool::new(false));
        self.running = Some(stop.clone());
        let ctx = ctx.clone();
        let sender = sender.clone();
        std::thread::spawn(crate::app::i18n::worker(move || {
            let result = guarded(|| {
                search::find_with(&buf, &query, options, || stop.load(Ordering::Relaxed))
            });
            let _ = sender.send(Message::Found { serial, result });
            ctx.request_repaint();
        }));
    }
    fn replace_all(&mut self, ctx: &Context, tab: &mut Tab, sender: &mpsc::Sender<Message>) {
        self.cancel();
        self.replacing = true;
        let id = tab.id;
        let (serial, options, query, template) = (
            self.serial,
            self.options,
            self.query.clone(),
            self.replacement.clone(),
        );
        let newline = tab.edit.newline;
        let batch = tab.edit.pending_edits();
        let stop = Arc::new(AtomicBool::new(false));
        self.running = Some(stop.clone());
        let ctx = ctx.clone();
        let sender = sender.clone();
        let job = std::thread::Builder::new()
            .name("replace-all".into())
            .spawn(crate::app::i18n::worker(move || {
                let result = guarded(|| {
                    let operation = search::ReplaceAll {
                        query: &query,
                        options,
                        template: &template,
                        newline,
                    };
                    operation
                        .prepare(batch, || stop.load(Ordering::Relaxed))
                        .map(Box::new)
                });
                if !stop.load(Ordering::Relaxed) {
                    let _ = sender.send(Message::Replaced { serial, id, result });
                    ctx.request_repaint();
                }
            }));
        if let Err(e) = job {
            self.cancel();
            self.notice = Some(msg!("替换未启动，{0}", e));
        }
    }
    pub fn replaced(
        &mut self,
        serial: u64,
        id: u64,
        result: Outcome<Box<PreparedEdits>>,
        tab: &mut Tab,
    ) {
        if !self.visible || !self.replacing || serial != self.serial || id != tab.id {
            return;
        }
        self.running = None;
        self.replacing = false;
        match result {
            Ok(done) => {
                let count = done.count();
                if tab.edit.apply_edits(*done) {
                    self.dismiss();
                    tab.changed();
                    tab.view.caret_changed();
                    self.notice = Some(msg!("已替换 {0} 处，Ctrl + Z 可撤销", count));
                } else {
                    self.notice = Some(tr!("文档已变化，替换已取消。").into());
                }
            }
            Err(e) => self.notice = Some(e),
        }
    }
}
