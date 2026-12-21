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
    suggested: bool,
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
    pub(super) fn initial(fresh: bool, recent: &[PathBuf]) -> Self {
        // Make the shipped examples discoverable without a startup scan or popup.
        Self {
            suggested: fresh,
            root: fresh
                .then(rabbit_markdown::documentation)
                .flatten()
                .filter(|docs| {
                    recent
                        .iter()
                        .all(|file| super::model::in_guides(file, docs))
                }),
            ..Self::default()
        }
    }

    fn choose(&mut self, root: Option<PathBuf>) {
        self.suggested = false;
        self.root = root;
    }

    // The first personal document restores the normal open-tab search. Never
    // switch to scanning its directory or replace a manually selected folder.
    pub(super) fn visit(&mut self, tab: &Tab) {
        if self.suggested
            && let Some(root) = &self.root
            && let Some(file) = tab.file.as_deref().or(tab.original.as_deref())
            && !super::model::in_guides(file, root)
        {
            self.choose(None);
            if self.visible {
                self.refresh(false);
            }
        }
    }

    pub(super) fn picker(&self) -> rfd::FileDialog {
        let picker = rfd::FileDialog::new();
        match &self.root {
            Some(dir) if dir.is_dir() => picker.set_directory(dir),
            _ => picker,
        }
    }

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
            .spawn(crate::app::i18n::worker(move || {
                let notify = |message| {
                    let _ = tx.send(message);
                    ctx.request_repaint();
                };
                if let Err(e) = index::run(request, &stop, &notify) {
                    notify(Update::Error(crate::app::i18n::error_chain(e)));
                }
            }));
        if let Err(e) = job {
            self.error = Some(msg!("无法开始搜索。{0}", e));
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
                        self.error = Some(tr!("文件夹搜索中断，请刷新重试。").into());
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
            msg!(
                "{0}{1} 行 · {2} 份文稿",
                s.hits,
                if s.capped { "+" } else { "" },
                s.files
            )
        } else {
            msg!("{0} 份文稿", s.hits)
        };
        if active {
            status.push_str(tr!("  正在搜索…"));
        } else if s.truncated || s.capped {
            status.push_str(tr!("  仅列出部分"));
        }
        if s.skipped > 0 {
            status.push_str(&msg!("  跳过 {0}", s.skipped));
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
        self.workspace
            .choose(Some(std::path::absolute(&path).unwrap_or(path)));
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
                    self.notice(tr!("这份文稿已关闭，请重新搜索。"));
                }
            }
            Source::Disk(path, _) => self.open_at(path, Some(route)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_initial_folder_is_idle_and_does_not_replace_a_session() {
        let first = Workspace::initial(true, &[]);
        assert_eq!(first.root, rabbit_markdown::documentation());
        assert!(!first.visible && first.worker.is_none() && first.due.is_none());
        assert!(Workspace::initial(false, &[]).root.is_none());
        assert!(
            Workspace::initial(true, &["personal.md".into()])
                .root
                .is_none()
        );
        if let Some(docs) = &first.root {
            let again = Workspace::initial(true, &[docs.join("使用指南.md")]);
            assert_eq!(again.root.as_ref(), Some(docs));
        }
    }

    #[test]
    fn keep_output_beside_user_documents_and_away_from_installed_guides() -> anyhow::Result<()> {
        let tmp = tempfile::tempdir()?;
        let file = tmp.path().join("自己的记录.md");
        std::fs::write(&file, "内容")?;
        let (mut tab, _) = Tab::open(&file)?;
        assert_eq!(tab.output_directory(), Some(tmp.path()));
        let mut workspace = Workspace::initial(true, &[]);
        workspace.visit(&tab);
        assert!(workspace.root.is_none());
        let selected = tmp.path().join("selected");
        workspace.choose(Some(selected.clone()));
        workspace.visit(&tab);
        assert_eq!(workspace.root, Some(selected));
        if let Some(docs) = rabbit_markdown::documentation() {
            let mut batch = crate::app::batch::Batch::default();
            batch.add([docs.join("examples/研究笔记.md")]);
            assert!(batch.folder.is_none());
            let base = docs.parent().unwrap();
            for name in [
                "README.md",
                "README.en.md",
                "README.zh-CN.md",
                "assets/guide.md",
                "models/README.md",
                "licenses/README.md",
            ] {
                tab.file = Some(base.join(name));
                assert_eq!(tab.output_directory(), None);
            }
            tab.file = Some(docs.join("examples/研究笔记.md"));
            assert_eq!(tab.output_directory(), None);
            #[cfg(windows)]
            {
                tab.file = Some(docs.with_file_name("DOCS").join("examples/研究笔记.md"));
                assert_eq!(tab.output_directory(), None);
            }
            #[cfg(unix)]
            {
                let link = tmp.path().join("reference.md");
                std::os::unix::fs::symlink(docs.join("使用指南.md"), &link)?;
                tab.file = Some(link);
                assert_eq!(tab.output_directory(), None);
            }
            tab.original = tab.file.take();
            assert_eq!(tab.output_directory(), None);
        }
        Ok(())
    }
}
