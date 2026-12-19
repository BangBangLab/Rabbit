//! A document may refer to images that have not been saved yet, as well as
//! images in an old location that can reappear through undo. Only explicitly
//! known Rabbit filenames can resolve outside the current document directory.
use super::{Scratch, managed, references, scratch, store_png};
use crate::{
    buffer::Buffer,
    storage::{self, Encoding, Stamp},
};
use anyhow::{Result, ensure};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::Arc,
};

#[derive(Clone)]
enum Origin {
    Private(Scratch),
    Published(Arc<PathBuf>),
}
impl Origin {
    fn path(&self) -> &Path {
        match self {
            Self::Private(dir) => dir.path(),
            Self::Published(dir) => dir,
        }
    }
}

/// Cheaply cloned by workers. A clone pins all temporary files for the lifetime
/// of an export, even if the document is closed or saved to a new location.
#[derive(Clone, Default)]
pub struct Images {
    root: PathBuf,
    sources: Arc<HashMap<String, Origin>>,
    staging: Option<Scratch>,
    observed: bool,
}

/// Read-only view used by layout and codecs. Resolving a name does no I/O.
/// Ordinary relative paths always refer to the document's own directory.
#[derive(Clone, Copy)]
pub struct Resolver<'a> {
    root: &'a Path,
    sources: Option<&'a HashMap<String, Origin>>,
}
impl<'a> From<&'a Images> for Resolver<'a> {
    fn from(images: &'a Images) -> Self {
        Self {
            root: &images.root,
            sources: Some(&images.sources),
        }
    }
}
impl<'a> From<&'a Path> for Resolver<'a> {
    fn from(root: &'a Path) -> Self {
        Self {
            root,
            sources: None,
        }
    }
}
impl<'a> From<&'a PathBuf> for Resolver<'a> {
    fn from(root: &'a PathBuf) -> Self {
        root.as_path().into()
    }
}
impl<'a> Resolver<'a> {
    fn source(self, name: &str) -> Option<&'a Path> {
        self.sources?.get(name).map(Origin::path)
    }
    pub fn directory(self, url: &str) -> &'a Path {
        managed::name(url)
            .and_then(|name| self.source(name))
            .unwrap_or(self.root)
    }
    fn transferable(self, dest: &Path) -> bool {
        self.sources
            .is_some_and(|m| m.values().any(|v| v.path() != dest))
            || (self.root != dest
                && !self.root.as_os_str().is_empty()
                && self.root.join("rabbit-assets").is_dir())
    }
    /// Copy images linked in this snapshot. Never walk the undo history or
    /// publish all of a document's source directories.
    fn transfer(self, dest: &Path, buf: &Buffer, only_pending: bool) -> Result<Vec<String>> {
        if !self.transferable(dest) {
            return Ok(Vec::new());
        }
        let mut copied = Vec::new();
        for name in references(buf)? {
            let origin = self.source(&name);
            let base = origin.unwrap_or(self.root);
            if base == dest || (only_pending && base == self.root) {
                continue;
            }
            if managed::copy_one(base, dest, &name)? {
                copied.push(name);
            } else {
                ensure!(
                    origin.is_none(),
                    "找不到原配图 {name}。请恢复该文件，或从正文移除图片引用。"
                );
            }
        }
        Ok(copied)
    }
    pub fn copy_to(self, dest: &Path, buf: &Buffer) -> Result<()> {
        self.transfer(dest, buf, false)?;
        Ok(())
    }
}
impl Images {
    pub fn new(root: &Path) -> Self {
        Self {
            root: root.to_owned(),
            ..Default::default()
        }
    }
    pub fn root(&self) -> &Path {
        &self.root
    }
    pub fn resolver(&self) -> Resolver<'_> {
        self.into()
    }

    /// Enumerate only the private scratch directory controlled by an import or
    /// clipboard conversion. No copying to the user's folder occurs on paste.
    pub fn attach(&mut self, dir: Scratch) -> Result<()> {
        let folder = dir.path().join("rabbit-assets");
        if !folder.try_exists()? {
            return Ok(());
        }
        let mut keys = Vec::new();
        for entry in std::fs::read_dir(&folder)? {
            let entry = entry?;
            let file = entry.file_name();
            let Some(name) = file.to_str() else { continue };
            if managed::name(&format!("rabbit-assets/{name}")).is_some()
                && entry.file_type()?.is_file()
            {
                ensure!(
                    !self.sources.contains_key(name),
                    "两张图片重名，请分别保存文稿。"
                );
                keys.push(name.to_owned());
            }
        }
        let sources = Arc::make_mut(&mut self.sources);
        sources.extend(keys.into_iter().map(|n| (n, Origin::Private(dir.clone()))));
        Ok(())
    }
    pub fn insert_png(&mut self, png: &[u8]) -> Result<String> {
        if self.staging.is_none() {
            self.staging = Some(scratch()?);
        }
        let dir = self.staging.as_ref().unwrap();
        let url = store_png(dir.path(), png)?;
        let name = managed::name(&url).expect("store_png creates a managed name");
        let previous = Arc::make_mut(&mut self.sources);
        ensure!(!previous.contains_key(name), "配图重名，请重试。");
        previous.insert(name.to_owned(), Origin::Private(dir.clone()));
        Ok(url)
    }
    pub(crate) fn draft(&self, dest: &Path, buf: &Buffer) -> Result<bool> {
        if !self.sources.values().any(|o| o.path() != self.root) {
            return Ok(false);
        }
        Ok(!self.resolver().transfer(dest, buf, true)?.is_empty())
    }

    /// Return the new bindings separately. The caller only installs them after
    /// the save succeeds. Changes to text made during the save remain dirty.
    pub fn save(
        &self,
        target: &Path,
        buf: &Buffer,
        previous: Option<&Buffer>,
        encoding: Encoding,
        expected: Option<Stamp>,
    ) -> Result<(Stamp, Self)> {
        ensure!(buf.writable(), "原文件读取异常，已停止保存。");
        ensure!(
            Stamp::read(target) == expected,
            "磁盘上的文件已变化，请先比较两个版本。"
        );
        let dest = storage::parent(target);
        let mut next = self.clone();
        // On the first save remember managed references from the document we
        // opened. Deleted pictures may come back via undo after Save As.
        if !self.observed
            && !self.root.as_os_str().is_empty()
            && self.root.join("rabbit-assets").is_dir()
            && let Some(snapshot) = previous
        {
            let origin = Origin::Published(Arc::new(self.root.clone()));
            let sources = Arc::make_mut(&mut next.sources);
            for name in references(snapshot)? {
                if !sources.contains_key(&name)
                    && self.root.join("rabbit-assets").join(&name).is_file()
                {
                    sources.insert(name, origin.clone());
                }
            }
        }
        next.observed = true;
        let copied = next.resolver().transfer(dest, buf, false)?;
        if !copied.is_empty() {
            let origin = Origin::Published(Arc::new(dest.to_owned()));
            let sources = Arc::make_mut(&mut next.sources);
            for name in copied {
                sources.insert(name, origin.clone());
            }
        }
        let stamp = storage::save(target, buf, encoding, expected)?;
        next.root = dest.to_owned();
        next.staging = None;
        Ok((stamp, next))
    }
}
