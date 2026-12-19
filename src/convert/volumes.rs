//! Bounded-memory export of an editable document snapshot. Plan physical
//! source ranges first. Publish a new directory only after every part and
//! its navigation index have been successfully written.
use super::{Format, pdf::PdfSettings};
use crate::{buffer::Buffer, storage};
use anyhow::{Context, Result, ensure};
use std::{
    fs,
    ops::Range,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};
mod links;
mod plan;
mod workers;
pub(super) use links::Page;
mod index;

#[derive(Clone, Copy, Debug)]
pub struct Settings {
    pub format: Format,
    /// 0 uses only the size goal. 2 starts a new part for H1 and H2.
    pub level: u8,
    pub kib: usize,
    /// Upper bound on concurrent layout jobs. Zero chooses automatically.
    pub jobs: usize,
    pub pdf: PdfSettings,
}
impl Settings {
    pub fn new(format: Format) -> Self {
        Self {
            format,
            level: 0,
            jobs: 0,
            kib: match format {
                Format::Pdf => 256,
                Format::Word => 512,
                Format::Markdown => 8192,
                _ => 2048,
            },
            pdf: PdfSettings::default(),
        }
    }
    pub fn validate(&self) -> Result<()> {
        ensure!(self.level <= 6, "章节层级应为 0 至 6。");
        ensure!(self.jobs <= 8, "并行任务数应为 0 至 8。");
        ensure!(
            (64..=16384).contains(&self.kib),
            "分卷大小应为 64 至 16384 KiB。"
        );
        if self.format == Format::Pdf {
            self.pdf.validate()?;
        }
        Ok(())
    }
}

#[derive(Clone, Debug)]
pub struct Part {
    pub range: Range<usize>,
    pub first: usize,
    pub last: usize,
    pub title: String,
    definitions: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Stage {
    #[default]
    Starting,
    Scanning(usize, usize),
    Linking(usize, usize),
    Writing(usize, usize),
    Publishing,
    Cancelled,
}
#[derive(Clone, Default)]
pub struct Progress(Arc<Mutex<Stage>>);
impl Progress {
    pub fn cancel(&self) {
        let mut stage = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if *stage != Stage::Publishing {
            *stage = Stage::Cancelled;
        }
    }
    pub fn stage(&self) -> Stage {
        *self.0.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn check(&self) -> Result<()> {
        ensure!(self.stage() != Stage::Cancelled, "已取消分卷导出。");
        Ok(())
    }
    fn set(&self, next: Stage) -> Result<()> {
        let mut stage = self.0.lock().unwrap_or_else(|e| e.into_inner());
        ensure!(*stage != Stage::Cancelled, "已取消分卷导出。");
        *stage = next;
        Ok(())
    }
}

#[derive(Debug)]
pub struct Completed {
    pub index: PathBuf,
    pub count: usize,
    pub notes: Vec<String>,
}

pub fn plan(buf: &Buffer, settings: Settings, progress: &Progress) -> Result<Vec<Part>> {
    settings.validate()?;
    ensure!(!buf.is_empty(), "这份文稿还没有内容。");
    ensure!(buf.writable(), "原文件读取异常，已停止分卷。");
    plan::scan(buf, settings, progress)
}

fn filename(part: usize, format: Format) -> String {
    format!("part-{:05}.{}", part + 1, format.extension())
}

/// Create an entirely new folder. Each worker owns a distinct set of
/// volume names in a private temporary sibling directory.
pub fn export<'a>(
    buf: &Buffer,
    base: impl Into<crate::assets::Resolver<'a>>,
    destination: &Path,
    title: &str,
    settings: Settings,
    progress: &Progress,
) -> Result<Completed> {
    let base = base.into();
    let parent = storage::parent(destination);
    ensure!(parent.is_dir(), "请选择已有的上级文件夹。");
    ensure!(
        destination.file_name().is_some() && !destination.try_exists()?,
        "目标文件夹已存在，请选择新名称。"
    );
    let parts = plan(buf, settings, progress)?;
    let mut notes = Vec::new();
    let format = settings.format;
    let catalogue = links::Catalogue::new(buf, &parts, format, progress, &mut notes)?;
    let temp = tempfile::Builder::new()
        .prefix(".rabbit-volumes-")
        .tempdir_in(parent)
        .context("无法在目标目录创建分卷")?;
    if format == Format::Markdown {
        progress.set(Stage::Writing(1, parts.len()))?;
        base.copy_to(temp.path(), buf)?;
    }
    let parallelism = settings.parallelism(parts.len());
    let gate = std::sync::RwLock::new(());
    workers::run(parts.len(), parallelism, progress, &mut notes, |i| {
        let part = &parts[i];
        let target = temp.path().join(filename(i, format));
        let write = || -> Result<Vec<String>> {
            let slice = buf.slice(part.range.clone());
            if format == Format::Markdown {
                storage::save(&target, &slice, storage::Encoding::Utf8, None)?;
                return Ok(vec![]);
            }
            let mut text = slice.full_text()?;
            catalogue.materialize(buf, i, &mut text)?;
            let (_shared, _exclusive);
            if parallelism > 1 && workers::heavy(&text, format) {
                _exclusive = gate.write().unwrap_or_else(|e| e.into_inner());
            } else {
                _shared = gate.read().unwrap_or_else(|e| e.into_inner());
            }
            progress.check()?;
            if format == Format::Html {
                let page = Page {
                    book: &catalogue,
                    at: i,
                    total: parts.len(),
                };
                let mut warnings = vec![];
                let normalized = super::normalize_for(&text, true);
                let output =
                    super::html::render(&normalized, base, &mut warnings, false, Some(page));
                storage::atomic_write(&target, None, |w| {
                    w.write_all(output.as_bytes())?;
                    Ok(())
                })?;
                return Ok(warnings);
            }
            if format == Format::Pdf {
                let result = super::pdf::compose(&Buffer::new(text), base, settings.pdf)?;
                result.save(&target, None)?;
                return Ok(result.notes);
            }
            super::export_with_stamp(&text, base, &target, format, None)
        };
        write().with_context(|| {
            format!(
                "第 {} 卷（原文第 {} 至 {} 行）导出失败",
                i + 1,
                part.first,
                part.last
            )
        })
    })?;
    ensure!(buf.writable(), "原文件读取异常，已停止导出。");
    index::write(&temp.path().join("index.html"), title, format, &parts)?;
    progress.set(Stage::Publishing)?;
    ensure!(
        !destination.try_exists()?,
        "目标文件夹已经存在，未覆盖任何文件。"
    );
    fs::rename(temp.path(), destination).context("无法发布分卷，请检查磁盘权限和文件夹名称")?;
    let _ = temp.keep();
    Ok(Completed {
        index: destination.join("index.html"),
        count: parts.len(),
        notes,
    })
}
