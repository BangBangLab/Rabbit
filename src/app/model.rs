//! A single tab owns its document snapshot, viewport and pending I/O state.
use super::{
    GUIDE,
    view::{Split, View},
};
use anyhow::Result;
use rabbit_markdown::{
    assets,
    recovery::{self, Draft},
};
use rabbit_markdown::{
    buffer::Buffer,
    convert,
    edit::Editor,
    storage::{self, Encoding, Stamp},
};
use std::{
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::Instant,
};

#[derive(Default)]
pub struct Reading {
    pub bytes: AtomicUsize,
    pub cancelled: AtomicBool,
}
impl Reading {
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::Relaxed);
    }
    pub fn cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Relaxed)
    }
}

pub struct Tab {
    pub id: u64,
    pub title: String,
    pub file: Option<PathBuf>,
    pub original: Option<PathBuf>,
    pub pending_fragment: Option<(String, u64, usize)>,
    pub images: assets::Images,
    /// A temporary choice for this tab only, never stored in history or drafts.
    pub remote_images: Option<bool>,
    pub stamp: Option<Stamp>,
    pub reading: Option<Arc<Reading>>,
    pub encoding: Encoding,
    pub edit: Editor,
    pub view: View,
    pub split: Option<Box<Split>>,
    pub demo: bool,
    pub saving: bool,
    pub count: Option<(u64, usize)>,
    pub dirty_since: Instant,
    pub pending_index: Option<(u64, Arc<AtomicBool>)>,
    pub outline_scroll: f32,
    pub outline_active: usize,
    pub outline_drag: Option<(usize, u64)>,
    pub draft: Option<Draft>,
    pub protected: Option<u64>,
    pub writing: bool,
    pub last_attempt: Instant,
    pub draft_failed: bool,
    pub bad_file_reported: bool,
    pub last_check: Instant,
    pub checking: bool,
    pub external: Option<Option<Stamp>>,
    pub dismissed: Option<Option<Stamp>>,
}
impl Drop for Tab {
    fn drop(&mut self) {
        if let Some(reading) = &self.reading {
            reading.cancel();
        }
        if let Some((_, cancel)) = &self.pending_index {
            cancel.store(true, Ordering::Relaxed);
        }
    }
}
pub(super) fn in_guides(path: &Path, docs: &Path) -> bool {
    path.ancestors()
        .any(|dir| super::links::same_path(dir, docs))
        || docs.parent().is_some_and(|base| {
            [
                "README.md",
                "README.en.md",
                "README.zh-CN.md",
                "assets/guide.md",
                "models/README.md",
                "licenses/README.md",
            ]
            .iter()
            .any(|name| super::links::same_path(path, &base.join(name)))
        })
}

pub(super) fn installed_guide(path: &Path) -> bool {
    let Some(docs) = rabbit_markdown::documentation() else {
        return false;
    };
    if in_guides(path, &docs) {
        return true;
    }
    // Resolve aliases only on explicit output operations, never on startup.
    match (path.canonicalize(), docs.canonicalize()) {
        (Ok(file), Ok(root)) => in_guides(&file, &root),
        _ => false,
    }
}

impl Tab {
    fn new(title: String, edit: Editor) -> Self {
        Self {
            id: 0,
            title,
            file: None,
            original: None,
            pending_fragment: None,
            images: assets::Images::default(),
            remote_images: None,
            stamp: None,
            reading: None,
            encoding: Encoding::Utf8,
            edit,
            view: View::default(),
            split: None,
            demo: false,
            saving: false,
            count: None,
            dirty_since: Instant::now(),
            pending_index: None,
            outline_scroll: 0.,
            outline_active: 0,
            outline_drag: None,
            draft: None,
            protected: None,
            writing: false,
            last_attempt: Instant::now(),
            draft_failed: false,
            bad_file_reported: false,
            last_check: Instant::now(),
            checking: false,
            external: None,
            dismissed: None,
        }
    }
    pub fn guide() -> Self {
        let mut tab = Self::new("快速入门.md".into(), Editor::text(GUIDE));
        tab.demo = true;
        tab.view.focused = false;
        tab
    }
    pub fn blank(n: usize) -> Self {
        let mut tab = Self::new(
            if n <= 1 {
                tr!("未命名.md").into()
            } else {
                msg!("未命名 {0}.md", n)
            },
            Editor::text(""),
        );
        tab.view.reveal = true;
        tab
    }
    pub fn imported(path: &Path, data: convert::Imported) -> Result<(Self, Vec<String>)> {
        let images = data.images(path)?;
        let mut tab = Self::new(
            format!(
                "{}.md",
                path.file_stem().unwrap_or_default().to_string_lossy()
            ),
            Editor::new(Buffer::new(data.text), "\n", false),
        );
        tab.original = Some(path.to_owned());
        tab.images = images;
        tab.view.focused = false;
        Ok((tab, data.notes))
    }
    pub fn open(path: &Path) -> Result<(Self, Vec<String>)> {
        if convert::needs_import(path) {
            return Self::imported(path, convert::import(path)?);
        }
        Ok((Self::from_opened(path, storage::open(path)?), vec![]))
    }
    pub fn from_opened(path: &Path, data: storage::Opened) -> Self {
        let mut tab = Self::new(
            file_name(path),
            Editor::new(data.buffer, data.newline, true),
        );
        tab.file = Some(path.to_owned());
        tab.stamp = Some(data.stamp);
        tab.encoding = data.encoding;
        tab.images = assets::Images::new(storage::parent(path));
        tab.view.focused = false;
        tab
    }
    pub fn is_blank(&self) -> bool {
        !self.edit.dirty() && self.file.is_none() && self.edit.buf.is_empty()
    }
    pub fn recover(data: recovery::Recovered) -> Result<Self> {
        let info = data.info;
        let mut edit = Editor::new(data.buffer, if info.crlf { "\r\n" } else { "\n" }, false);
        if let Some(saved) = data.saved {
            edit.mark_saved(saved);
        }
        edit.select(info.anchor, info.head);
        let mut tab = Self::new(info.title, edit);
        tab.view.source = info.source;
        tab.view.caret_changed();
        tab.file = info.file;
        if let Some(file) = &tab.file {
            tab.images = assets::Images::new(storage::parent(file));
        }
        if let Some(dir) = data.resources {
            tab.images.attach(dir)?;
        }
        tab.stamp = info.stamp;
        tab.encoding = info.encoding;
        tab.draft = Some(data.draft);
        tab.protected = Some(tab.edit.revision);
        Ok(tab)
    }
    pub fn forget_draft(&mut self) {
        if let Some(draft) = self.draft.take() {
            draft.forget();
        }
        self.protected = None;
        self.draft_failed = false;
    }
    pub fn recovery_info(&self) -> recovery::Info {
        let excerpt = self.reading.is_some();
        recovery::Info {
            title: if excerpt {
                self.excerpt_title()
            } else {
                self.title.clone()
            },
            file: if excerpt { None } else { self.file.clone() },
            stamp: if excerpt { None } else { self.stamp },
            encoding: if excerpt {
                Encoding::Utf8
            } else {
                self.encoding
            },
            anchor: self.edit.sel.anchor,
            head: self.edit.sel.head,
            crlf: self.edit.newline == "\r\n",
            source: self.view.source,
        }
    }
    pub fn excerpt_title(&self) -> String {
        let stem = Path::new(&self.title)
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy();
        msg!("{0} · 开头摘录.md", stem)
    }
    pub fn info(&self) -> String {
        self.file
            .as_ref()
            .or(self.original.as_ref())
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| self.title.clone())
    }
    pub fn excerpt(&self) -> Option<(&'static str, std::ops::Range<usize>)> {
        if !self.edit.sel.empty() {
            return Some((tr!("选区"), self.edit.sel.range()));
        }
        let s = self.edit.section(self.edit.sel.head)?;
        Some((tr!("当前章节"), s.start..s.end))
    }
    /// Keep the document's base for images, but never suggest the installation
    /// directory as the destination for edited examples or exports.
    pub fn output_directory(&self) -> Option<&Path> {
        let path = self.file.as_deref().or(self.original.as_deref())?;
        (!installed_guide(path)).then(|| storage::parent(path))
    }

    pub fn template(&self, ext: &str) -> String {
        let mut name = PathBuf::from(&self.title);
        if self.is_blank() || (self.file.is_none() && !self.demo && self.original.is_none()) {
            let line = self.edit.buf.line_from(0);
            let title = line
                .text
                .trim()
                .trim_start_matches('#')
                .trim()
                .chars()
                .filter(|c| !r#"\/:*?"<>|"#.contains(*c))
                .take(56)
                .collect::<String>();
            if !title.is_empty() {
                name = PathBuf::from(format!("{title}.md"));
            }
        }
        name.set_extension(ext);
        name.to_string_lossy().into_owned()
    }
    pub fn changed(&mut self) {
        self.dirty_since = Instant::now();
        if self
            .pending_index
            .as_ref()
            .is_some_and(|(rev, _)| !self.edit.scanning(*rev))
            && let Some((_, cancel)) = self.pending_index.take()
        {
            cancel.store(true, Ordering::Relaxed);
        }
    }
    pub fn insert_image(&mut self, bytes: &[u8], label: &str) -> Result<()> {
        anyhow::ensure!(!self.saving, tr!("保存结束后即可插入图片。"));
        let file = self.images.insert_png(bytes)?;
        let start = self.edit.sel.range().start;
        let mut s = format!("![{}]({file})", label.replace(['[', ']'], ""));
        if start > 0 && self.edit.buf.byte(start - 1) != Some(b'\n') {
            s.insert_str(0, self.edit.newline);
        }
        s.push_str(self.edit.newline);
        self.edit.insert(&s);
        self.view.caret_changed();
        self.changed();
        Ok(())
    }
}

pub fn file_name(path: &Path) -> String {
    path.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}
pub fn size(n: usize) -> String {
    match n {
        0..=1023 => format!("{n} B"),
        1024..=1_048_575 => format!("{:.1} KiB", n as f64 / 1024.),
        1_048_576..=1_073_741_823 => format!("{:.1} MiB", n as f64 / 1_048_576.),
        _ => format!("{:.2} GiB", n as f64 / 1_073_741_824.),
    }
}
