//! Durable local drafts. File locks isolate running windows. Document saves
//! never depend on a successful recovery write.
use crate::{
    assets,
    buffer::Buffer,
    storage::{self, Encoding, Stamp},
};
use anyhow::{Context, Result, bail, ensure};
use flate2::{Compression, read::ZlibDecoder, write::ZlibEncoder};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File},
    io::{BufReader, Read, Write},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

const MAGIC: &[u8] = b"RabbitDraft\x01";
const DATA: &str = "document.rbd";
const LOCK: &str = "open.lock";
const FULL_LIMIT: usize = 16 * 1024 * 1024;
pub fn root() -> PathBuf {
    storage::config_dir().join("drafts")
}

struct Slot {
    dir: PathBuf,
    _lock: File,
    forget: AtomicBool,
}
impl Drop for Slot {
    fn drop(&mut self) {
        if self.forget.load(Ordering::Acquire) {
            let _ = fs::remove_file(self.dir.join(DATA));
            let assets = self.dir.join("rabbit-assets");
            if assets
                .symlink_metadata()
                .is_ok_and(|m| m.file_type().is_dir())
                && let Ok(files) = fs::read_dir(&assets)
            {
                for file in files.flatten() {
                    let name = file.file_name();
                    let name = name.to_string_lossy();
                    if file.file_type().is_ok_and(|kind| kind.is_file())
                        && (name.starts_with("image-") || name.starts_with("figure-"))
                        && name.ends_with(".png")
                    {
                        let _ = fs::remove_file(file.path());
                    }
                }
                let _ = fs::remove_dir(assets);
            }
            let _ = fs::remove_file(self.dir.join(LOCK));
            let _ = fs::remove_dir(&self.dir);
        }
    }
}

#[derive(Clone)]
pub struct Draft(Arc<Slot>);

#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct Info {
    pub title: String,
    pub file: Option<PathBuf>,
    pub stamp: Option<Stamp>,
    pub encoding: Encoding,
    pub crlf: bool,
    pub anchor: usize,
    pub head: usize,
    pub source: bool,
}
#[derive(Serialize, Deserialize)]
struct Header {
    info: Info,
    incremental: bool,
    with_resources: bool,
}

pub struct Recovered {
    pub draft: Draft,
    pub info: Info,
    pub buffer: Buffer,
    pub saved: Option<Buffer>,
    pub resources: Option<assets::Scratch>,
    pub conflict: bool,
}
impl Draft {
    pub fn create(root: &Path) -> Result<Self> {
        fs::create_dir_all(root)?;
        let dir = tempfile::Builder::new().prefix("draft-").tempdir_in(root)?;
        let lock = File::create_new(dir.path().join(LOCK))?;
        lock.try_lock()?;
        Ok(Self(Arc::new(Slot {
            dir: dir.keep(),
            _lock: lock,
            forget: AtomicBool::new(false),
        })))
    }
    pub fn path(&self) -> PathBuf {
        self.0.dir.join(DATA)
    }
    /// Remove only after an explicit discard or a verified document save.
    /// Waiting for the last worker also prevents a late write resurrecting it.
    pub fn forget(&self) {
        self.0.forget.store(true, Ordering::Release);
    }
    pub fn discover(root: &Path) -> Result<Vec<Self>> {
        if !root.exists() {
            return Ok(vec![]);
        }
        let mut drafts = vec![];
        for entry in fs::read_dir(root)?.flatten() {
            if !entry.file_name().to_string_lossy().starts_with("draft-")
                || !entry.file_type()?.is_dir()
            {
                continue;
            }
            let dir = entry.path();
            if !dir
                .join(DATA)
                .symlink_metadata()
                .is_ok_and(|m| m.file_type().is_file())
            {
                continue;
            }
            let Ok(lock) = File::options().read(true).write(true).open(dir.join(LOCK)) else {
                continue;
            };
            if lock.try_lock().is_err() {
                continue;
            }
            drafts.push(Self(Arc::new(Slot {
                dir,
                _lock: lock,
                forget: AtomicBool::new(false),
            })));
        }
        drafts.sort_by_key(|d| d.path().metadata().and_then(|m| m.modified()).ok());
        Ok(drafts)
    }
    pub fn write(
        &self,
        info: Info,
        buffer: &Buffer,
        saved: Option<&Buffer>,
        scratch: Option<&assets::Scratch>,
    ) -> Result<()> {
        self.write_using(info, buffer, saved, |dir| {
            if let Some(resources) = scratch {
                assets::save(resources.path(), dir, buffer)?;
            }
            Ok(scratch.is_some())
        })
    }
    pub fn write_with_images(
        &self,
        info: Info,
        buffer: &Buffer,
        saved: Option<&Buffer>,
        images: &assets::Images,
    ) -> Result<()> {
        self.write_using(info, buffer, saved, |dir| images.draft(dir, buffer))
    }
    fn write_using(
        &self,
        info: Info,
        buffer: &Buffer,
        saved: Option<&Buffer>,
        write_images: impl FnOnce(&Path) -> Result<bool>,
    ) -> Result<()> {
        if self.0.forget.load(Ordering::Acquire) {
            return Ok(());
        }
        let incremental = buffer.len() > FULL_LIMIT
            && info.file.is_some()
            && info.stamp.is_some()
            && saved.is_some();
        let with_resources = write_images(&self.0.dir)?;
        let header = serde_json::to_vec(&Header {
            info,
            incremental,
            with_resources,
        })?;
        ensure!(header.len() <= 256 * 1024, "文件名过长，无法暂存。");
        let path = self.path();
        storage::atomic_write(&path, Stamp::read(&path), |w| {
            w.write_all(MAGIC)?;
            let mut zip = ZlibEncoder::new(w, Compression::fast());
            zip.write_all(&(header.len() as u32).to_le_bytes())?;
            zip.write_all(&header)?;
            buffer.checkpoint(if incremental { saved } else { None }, &mut zip)?;
            zip.finish()?;
            Ok(())
        })?;
        Ok(())
    }
    pub fn read(self) -> Result<Recovered> {
        let path = self.path();
        let mut f = BufReader::new(File::open(&path)?);
        let mut magic = [0u8; MAGIC.len()];
        f.read_exact(&mut magic)?;
        ensure!(magic == MAGIC, "无法识别恢复文件。");
        let mut zip = ZlibDecoder::new(f);
        let mut size = [0; 4];
        zip.read_exact(&mut size)?;
        let n = u32::from_le_bytes(size) as usize;
        ensure!(n <= 256 * 1024, "恢复文件头异常。");
        let mut header = vec![0; n];
        zip.read_exact(&mut header)?;
        let Header {
            mut info,
            incremental,
            with_resources,
        } = serde_json::from_slice(&header)?;
        let mut saved = None;
        let mut conflict = false;
        if let Some(path) = info.file.as_ref() {
            if let Some(expected) = info.stamp
                && Stamp::read(path) == Some(expected)
                && let Ok(opened) = storage::open_progress(path, Some(info.encoding), |_| Ok(()))
                && opened.stamp == expected
            {
                saved = Some(opened.buffer);
            } else {
                if incremental {
                    bail!(
                        "「{}」原文件已移动或更改，无法自动合并增量记录。请恢复相同的原文件后重试。",
                        info.title
                    );
                }
                info.file = None;
                info.stamp = None;
                conflict = true;
            }
        }
        if incremental && saved.is_none() {
            bail!("大文件恢复所需的原文件不可用。");
        }
        let buffer =
            Buffer::restore_checkpoint(if incremental { saved.as_ref() } else { None }, &mut zip)
                .context("无法还原上次编辑")?;
        ensure!(zip.read(&mut [0])? == 0, "恢复记录损坏。");
        let resources = if with_resources {
            let dir = assets::scratch()?;
            assets::save(&self.0.dir, dir.path(), &buffer)?;
            Some(dir)
        } else {
            None
        };
        Ok(Recovered {
            draft: self,
            info,
            buffer,
            saved,
            resources,
            conflict,
        })
    }
}
