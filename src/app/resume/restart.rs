//! A one-time handoff between the two application processes. No document
//! contents or restart history are written into the preferences file.
use super::{Encoding, Path, PathBuf, Position, Preferences, Rabbit, Runtime, Stamp, Tab, convert};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
pub(in crate::app) struct Snapshot {
    tabs: Vec<Entry>,
    active: usize,
    folder: Option<PathBuf>,
    untitled: usize,
    focus: bool,
    pub size: [f32; 2],
    pub maximized: bool,
    pub fullscreen: bool,
}

#[derive(Serialize, Deserialize)]
struct Entry {
    document: Document,
    position: Position,
    block_remote: bool,
}

#[derive(Serialize, Deserialize)]
enum Document {
    File {
        path: PathBuf,
        stamp: Stamp,
        encoding: Encoding,
    },
    Draft(PathBuf),
    Guide,
    Blank(String),
}

impl Entry {
    fn capture(tab: &Tab) -> Result<Self> {
        ensure!(
            !tab.saving && !tab.writing && tab.reading.is_none(),
            tr!("文稿正在读写。")
        );
        let document = if tab.edit.dirty() {
            let slot = tab
                .draft
                .as_ref()
                .filter(|_| !tab.draft_failed && tab.protected == Some(tab.edit.revision))
                .context(tr!("请先保存未暂存的修改。"))?;
            ensure!(slot.path().is_file(), tr!("找不到暂存文件，请先保存文稿。"));
            Document::Draft(slot.path())
        } else if let (Some(path), Some(stamp)) = (&tab.file, tab.stamp) {
            ensure!(
                path.is_absolute() && !convert::needs_import(path),
                tr!("请先保存文稿。")
            );
            Document::File {
                path: path.clone(),
                stamp,
                encoding: tab.encoding,
            }
        } else if tab.demo {
            Document::Guide
        } else {
            ensure!(tab.is_blank(), tr!("请先保存文稿。"));
            Document::Blank(tab.title.clone())
        };
        Ok(Self {
            document,
            position: Position::capture(tab),
            block_remote: tab.remote_images == Some(false),
        })
    }

    fn path(&self) -> Option<&Path> {
        match &self.document {
            Document::File { path, .. } if path.is_absolute() && !convert::needs_import(path) => {
                Some(path)
            }
            _ => None,
        }
    }
}

impl Runtime {
    fn restarting_file(&self, path: &Path) -> Option<&Entry> {
        self.restart
            .as_ref()?
            .tabs
            .iter()
            .find(|entry| entry.path() == Some(path))
    }

    pub(in crate::app) fn encoding_hint(&self, path: &Path) -> Option<(Stamp, Encoding)> {
        match self.restarting_file(path)?.document {
            Document::File {
                stamp, encoding, ..
            } => Some((stamp, encoding)),
            _ => None,
        }
    }

    pub(in crate::app) fn restore_place(&self, prefs: &Preferences, tab: &mut Tab, navigate: bool) {
        if let Some(entry) = tab
            .file
            .as_deref()
            .and_then(|path| self.restarting_file(path))
        {
            if entry.block_remote {
                tab.remote_images = Some(false);
            }
            if let Document::File {
                stamp, encoding, ..
            } = entry.document
                && tab.stamp == Some(stamp)
                && tab.encoding == encoding
                && !tab.edit.dirty()
            {
                entry.position.restore(tab, navigate);
            }
        } else {
            prefs.restore_place(tab, navigate);
        }
    }
}

impl Rabbit {
    pub(in crate::app) fn restart_snapshot(&self) -> Result<Snapshot> {
        let size = self.ctx.content_rect().size();
        Ok(Snapshot {
            tabs: self
                .session
                .tabs()
                .iter()
                .map(Entry::capture)
                .collect::<Result<_>>()?,
            active: self.session.active_index(),
            folder: self.workspace.root.clone(),
            untitled: self.session.untitled,
            focus: self.window.focus_mode,
            size: [size.x.clamp(640., 16384.), size.y.clamp(420., 16384.)],
            maximized: self.ctx.input(|i| i.viewport().maximized.unwrap_or(false)),
            fullscreen: self.window.full,
        })
    }

    pub(in crate::app) fn begin_restart(&mut self, snapshot: Snapshot) {
        self.window.focus_mode = snapshot.focus;
        self.window.full = snapshot.fullscreen;
        self.workspace.root = snapshot.folder.clone().filter(|p| p.is_absolute());
        self.session.untitled = snapshot.untitled;
        // Use the ordinary asynchronous opener, including its large-file preview.
        let mut paths = snapshot
            .tabs
            .iter()
            .enumerate()
            .filter_map(|(index, entry)| entry.path().map(|p| (index, p.to_owned())))
            .collect::<Vec<_>>();
        paths.sort_by_key(|(i, _)| *i != snapshot.active);
        self.resume.queue = paths.into_iter().map(|(_, path)| path).collect();
        self.resume.restart = Some(snapshot);
        self.next_in_session();
    }

    pub(super) fn finish_restart(&mut self, snapshot: Snapshot) {
        let previous = self.tab().id;
        let mut opened = self.session.take_for_restart();
        let mut restored = Vec::with_capacity(opened.len());
        let mut active = None;
        for (rank, entry) in snapshot.tabs.into_iter().enumerate() {
            let mut tab = match entry.document {
                Document::File { path, .. } => {
                    let Some(i) = opened.iter().position(|t| t.file.as_ref() == Some(&path)) else {
                        continue;
                    };
                    // The normal read path already restored the position. Leave
                    // later input and scroll events alone.
                    opened.remove(i)
                }
                Document::Draft(slot) => {
                    let Some(i) = opened
                        .iter()
                        .position(|t| t.draft.as_ref().is_some_and(|d| d.path() == slot))
                    else {
                        self.resume.skipped += 1;
                        continue;
                    };
                    let mut tab = opened.remove(i);
                    if tab.protected == Some(tab.edit.revision) {
                        entry.position.restore(&mut tab, true);
                    }
                    tab
                }
                Document::Blank(_) | Document::Guide => {
                    let mut tab = match entry.document {
                        Document::Blank(title) => {
                            let mut blank = Tab::blank(1);
                            blank.title = title;
                            blank
                        }
                        _ => Tab::guide(),
                    };
                    self.session.assign_id(&mut tab);
                    entry.position.restore(&mut tab, true);
                    tab
                }
            };
            if entry.block_remote {
                tab.remote_images = Some(false);
            }
            if rank == snapshot.active {
                active = Some(restored.len());
            }
            restored.push(tab);
        }
        // Keep independently recovered drafts, new documents and user input.
        // Only discard the untouched temporary startup placeholder.
        if !restored.is_empty() {
            opened.retain(|t| t.id != 1 || !t.is_blank() || t.saving);
        }
        if let Some(extra) = opened
            .iter()
            .position(|t| t.id == previous && (t.edit.dirty() || t.file.is_some()))
        {
            active = Some(restored.len() + extra);
        }
        restored.append(&mut opened);
        self.session.restore(restored, active.unwrap_or(0));
        if self.tab().id != previous {
            self.overlays.viewer = None;
        }
        self.ctx.request_repaint();
    }
}
