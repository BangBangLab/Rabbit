//! Visit the selected folder in deterministic order, preferring open tab snapshots.
use super::{Document, MAX_FILES, Search, Snapshot, Source, Update, path_label};
use anyhow::{Context, Result, ensure};
use rabbit_markdown::convert;
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
    sync::atomic::Ordering,
};

fn excluded(name: &str, dir: bool) -> bool {
    name.starts_with('.')
        || name.starts_with("~$")
        || dir
            && matches!(
                name.to_ascii_lowercase().as_str(),
                "node_modules"
                    | "target"
                    | "dist"
                    | "build"
                    | "__pycache__"
                    | "rabbit-assets"
                    | "$recycle.bin"
                    | "system volume information"
            )
}
fn hidden(entry: &fs::DirEntry) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // Hidden, system, reparse point or offline placeholder.
        entry.metadata().map_or(true, |m| {
            m.file_attributes() & (2 | 4 | 0x400 | 0x1000) != 0
        })
    }
    #[cfg(not(windows))]
    {
        let _ = entry;
        false
    }
}
fn key(p: &Path) -> PathBuf {
    #[cfg(windows)]
    {
        let mut name = p.as_os_str().to_owned();
        name.make_ascii_lowercase();
        name.into()
    }
    #[cfg(not(windows))]
    {
        p.to_owned()
    }
}

impl<F: FnMut(Update)> Search<'_, F> {
    pub(super) fn walk(&mut self, root: PathBuf, snapshots: Vec<Snapshot>) -> Result<()> {
        ensure!(root.is_dir(), tr!("文件夹已移动或无法读取，请重新选择。"));
        let mut open = snapshots
            .into_iter()
            .filter_map(|e| Some((key(e.path.as_ref()?), e)))
            .collect::<HashMap<_, _>>();
        let mut stack = vec![(root.clone(), 0)];
        let mut entries = 0;
        'walk: while let Some((dir, depth)) = stack.pop() {
            if self.stop() {
                self.stats.truncated = true;
                break;
            }
            let list = match fs::read_dir(&dir) {
                Ok(list) => list,
                Err(e) if dir == root => return Err(e).context(tr!("无法打开该文件夹")),
                Err(_) => {
                    self.stats.skipped += 1;
                    continue;
                }
            };
            let mut files = Vec::new();
            let mut dirs = Vec::new();
            for entry in list {
                if self.cancel.load(Ordering::Relaxed) {
                    return Ok(());
                }
                entries += 1;
                if entries > 500_000 {
                    self.stats.truncated = true;
                    break;
                }
                let Ok(entry) = entry else {
                    self.stats.skipped += 1;
                    continue;
                };
                let Ok(kind) = entry.file_type() else {
                    self.stats.skipped += 1;
                    continue;
                };
                let name = entry.file_name();
                let s = name.to_string_lossy();
                if kind.is_symlink() || excluded(&s, kind.is_dir()) || hidden(&entry) {
                    continue;
                }
                if kind.is_dir() {
                    if depth >= 48 {
                        self.stats.truncated = true;
                        continue;
                    }
                    dirs.push(entry.path());
                } else if kind.is_file()
                    && convert::TEXT_INPUTS.contains(&convert::ext(Path::new(&name)).as_str())
                {
                    if files.len() + self.stats.files >= MAX_FILES {
                        self.stats.truncated = true;
                        break;
                    }
                    files.push(entry);
                }
            }
            dirs.sort();
            stack.extend(dirs.into_iter().rev().map(|d| (d, depth + 1)));
            files.sort_by_key(|e| e.file_name());
            for entry in files {
                if self.stop() {
                    if self.stats.files >= MAX_FILES {
                        self.stats.truncated = true;
                    } else {
                        self.stats.capped = true;
                    }
                    break 'walk;
                }
                let path = entry.path();
                if let Some(doc) = open.remove(&key(&path)) {
                    self.visit(Document::open(doc, Some(&root)));
                    continue;
                }
                let Ok(meta) = entry.metadata() else {
                    self.stats.skipped += 1;
                    continue;
                };
                self.visit(Document {
                    title: entry.file_name().to_string_lossy().into_owned(),
                    folder: path_label(&path, Some(&root)),
                    source: Source::Disk(path, meta.into()),
                    edited: false,
                    buf: None,
                });
            }
            if entries > 500_000 {
                break;
            }
        }
        Ok(())
    }
}
