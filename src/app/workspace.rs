//! Keyboard-friendly note switcher. Searching a directory is opt-in. Paths,
//! queries and excerpts are retained only in the current application session.
mod index;
mod panel;
mod results;
use super::{Rabbit, links::Route, model::Tab};
use eframe::egui::Context;
use index::{Item, Request, Snapshot, Stats, Update};
pub(super) use index::{Location, Source};
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};

struct Worker {
    cancel: Arc<AtomicBool>,
    rx: mpsc::Receiver<Update>,
}
impl Drop for Worker {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Relaxed);
    }
}

#[derive(Default)]
pub(super) struct Workspace {
    pub visible: bool,
    pub root: Option<PathBuf>,
    content: bool,
    query: [String; 2],
    case: bool,
    items: Vec<Item>,
    stats: Stats,
    error: Option<String>,
    focus: bool,
    selected: usize,
    worker: Option<Worker>,
    due: Option<Instant>,
    scroll: Option<f32>,
    enter: bool,
}
impl Workspace {
    pub fn open(&mut self, content: bool, term: Option<String>) {
        self.visible = true;
        self.focus = true;
        self.content = content;
        if let Some(s) = term {
            self.query[1] = s;
        }
        self.refresh(false);
    }
    fn refresh(&mut self, delay: bool) {
        self.worker = None;
        self.items.clear();
        self.stats = Stats::default();
        self.selected = 0;
        self.scroll = Some(0.);
        self.error = None;
        self.enter = false;
        self.due = Some(
            Instant::now()
                + if delay {
                    Duration::from_millis(145)
                } else {
                    Duration::ZERO
                },
        );
    }
    fn close(&mut self) {
        self.visible = false;
        self.worker = None;
        self.due = None;
        self.items.clear();
    }
    fn start(&mut self, ctx: &Context, tabs: &[Tab]) {
        let (tx, rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let stop = cancel.clone();
        let request = Request {
            root: self.root.clone(),
            snapshots: tabs
                .iter()
                .map(|t| Snapshot {
                    id: t.id,
                    revision: t.edit.revision,
                    title: t.title.clone(),
                    dirty: t.edit.dirty(),
                    path: t.file.clone(),
                    buf: t.edit.buf.clone(),
                })
                .collect(),
            query: self.query[usize::from(self.content)].clone(),
            content: self.content,
            case: self.case,
        };
        let ctx = ctx.clone();
        let job = std::thread::Builder::new()
            .name("rabbit-folder".into())
            .spawn(move || {
                let notify = |message| {
                    let _ = tx.send(message);
                    ctx.request_repaint();
                };
                if let Err(e) = index::run(request, &stop, &notify) {
                    notify(Update::Error(format!("{e:#}")));
                }
            });
        if let Err(e) = job {
            self.error = Some(format!("无法开始搜索。{e}"));
        } else {
            self.worker = Some(Worker { cancel, rx });
        }
    }
    fn poll(&mut self, ctx: &Context, tabs: &[Tab]) {
        if let Some(t) = self.due {
            let remaining = t.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                self.due = None;
                self.start(ctx, tabs);
            } else {
                ctx.request_repaint_after(remaining);
            }
        }
        if let Some(worker) = &self.worker {
            loop {
                match worker.rx.try_recv() {
                    Ok(Update::Rows(mut items, stats)) => {
                        self.stats = stats;
                        self.items.append(&mut items);
                    }
                    Ok(Update::Done(stats)) => {
                        self.stats = stats;
                        self.worker = None;
                        break;
                    }
                    Ok(Update::Error(e)) => {
                        self.error = Some(e);
                        self.worker = None;
                        break;
                    }
                    Err(mpsc::TryRecvError::Disconnected) => {
                        self.error = Some("文件夹搜索中断，请刷新重试。".into());
                        self.worker = None;
                        break;
                    }
                    Err(mpsc::TryRecvError::Empty) => {
                        ctx.request_repaint_after(Duration::from_millis(120));
                        break;
                    }
                }
            }
        }
    }
    fn summary(&self) -> String {
        let s = self.stats;
        let active = self.worker.is_some() || self.due.is_some();
        let matches = self.content && !self.query[1].is_empty();
        let mut status = if matches {
            format!(
                "{}{} 行 · {} 份文稿",
                s.hits,
                if s.capped { "+" } else { "" },
                s.files
            )
        } else {
            format!("{} 份文稿", s.hits)
        };
        if active {
            status.push_str("  正在搜索…");
        } else if s.truncated || s.capped {
            status.push_str("  仅列出部分");
        }
        if s.skipped > 0 {
            status.push_str(&format!("  跳过 {}", s.skipped));
        }
        status
    }
}

impl Rabbit {
    pub(super) fn workspace_search(&mut self, content: bool) {
        self.find.dismiss();
        let edit = &self.tab().edit;
        let selected = (content && edit.sel.range().len() <= 1024)
            .then(|| edit.selected())
            .filter(|s| !s.trim().is_empty() && !s.contains(['\n', '\r']));
        self.workspace.open(content, selected);
    }
    pub(super) fn open_folder(&mut self, path: PathBuf) {
        self.overlays.commands = None;
        self.overlays.menu = None;
        self.find.dismiss();
        self.workspace.root = Some(std::path::absolute(&path).unwrap_or(path));
        self.workspace.open(false, None);
    }
    pub(super) fn go_result(&mut self, location: Location) {
        let route = Route {
            origin: self.tab().id,
            fragment: String::new(),
            location: Some(location.clone()),
        };
        match location.source {
            Source::Open { id, .. } => {
                if let Some(i) = self.session.tabs().iter().position(|t| t.id == id) {
                    self.switch(i);
                    self.arrive(route);
                } else {
                    self.notice("这份文稿已关闭，请重新搜索。");
                }
            }
            Source::Disk(path, _) => self.open_at(path, Some(route)),
        }
    }
}
