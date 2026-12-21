//! File conversion shared by the editor's queue and the command line.
mod batch;
use super::{Format, export_buffer, import, needs_import};
use crate::{
    buffer::Buffer,
    storage::{self, Stamp},
    syntax::Structure,
};
use anyhow::{Context, Result, bail, ensure};
pub use batch::{BatchEvent, BatchOptions, run_batch};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    time::Duration,
};

#[derive(Default, Debug)]
pub enum Scope {
    #[default]
    All,
    Lines {
        first: usize,
        last: usize,
    },
    Section(String),
}

impl Scope {
    pub fn select(&self, buf: Buffer) -> Result<Buffer> {
        match self {
            Self::All => Ok(buf),
            Self::Lines { first, last } => {
                ensure!(
                    *first > 0 && last >= first && *last < usize::MAX,
                    "行号从 1 开始，末行不能小于起始行。"
                );
                loop {
                    ensure!(buf.writable(), "文件读取失败或包含无效的 UTF-8。");
                    if buf.indexed() >= 1. || buf.goto_line(last + 1).is_some() {
                        break;
                    }
                    std::thread::sleep(Duration::from_millis(2));
                }
                let start = buf.goto_line(*first).context("起始行超出了文档末尾")?;
                ensure!(buf.goto_line(*last).is_some(), "末行超出了文档末尾");
                let end = buf.goto_line(last + 1).unwrap_or(buf.len());
                Ok(buf.slice(start..end))
            }
            Self::Section(name) => {
                let name = name.trim();
                ensure!(!name.is_empty(), "请输入完整的标题文字。");
                let structure = Structure::scan_sections(&buf);
                ensure!(buf.writable(), "文件读取失败或包含无效的 UTF-8。");
                ensure!(
                    !structure.truncated,
                    "大纲索引不完整，无法确认标题唯一，请使用 --lines 指定行号范围。"
                );
                let mut found = structure
                    .headings
                    .iter()
                    .filter(|h| h.label() == name || h.title.as_ref() == name);
                let target = found
                    .next()
                    .context("没有找到对应的标题，请核对标题文字或改用 --lines")?;
                ensure!(
                    found.next().is_none(),
                    "存在同名标题，请使用 --lines 指定行号范围。"
                );
                let range = structure
                    .section(target.at, Some(buf.len()))
                    .context("此章节超出了大纲索引范围，请使用 --lines 导出。")?;
                Ok(buf.slice(range.start..range.end))
            }
        }
    }
}

#[derive(Debug, Clone)]
pub struct Job {
    pub source: PathBuf,
    pub target: PathBuf,
    format: Format,
    expected: Option<Stamp>,
}

fn supported(p: &Path) -> bool {
    needs_import(p) || Format::from_path(p).is_ok()
}

impl Job {
    pub fn new(source: PathBuf, target: PathBuf, replace: bool) -> Result<Self> {
        ensure!(source.is_file(), "找不到输入文档 {}", source.display());
        ensure!(
            supported(&source),
            "暂不支持此输入格式 {}",
            source.display()
        );
        let format = Format::from_path(&target)?;
        let expected = Stamp::read(&target);
        if expected.is_some() {
            ensure!(
                source.canonicalize()? != target.canonicalize()?,
                "输入和输出不能是同一个文件。"
            );
            ensure!(replace, "目标已存在。如需覆盖，请加 --force。");
            ensure!(
                target.symlink_metadata()?.file_type().is_file(),
                "请选择普通文件作为输出。"
            );
        }
        Ok(Self {
            source,
            target,
            format,
            expected,
        })
    }

    pub fn run(&self, scope: &Scope) -> Result<Vec<String>> {
        self.run_with_pdf(scope, None)
    }
    pub fn run_with_pdf(
        &self,
        scope: &Scope,
        settings: Option<super::pdf::PdfSettings>,
    ) -> Result<Vec<String>> {
        self.run_with_options(scope, settings, None)
    }
    pub fn run_with_options(
        &self,
        scope: &Scope,
        settings: Option<super::pdf::PdfSettings>,
        pdf_input: Option<&super::pdf::PdfImport>,
    ) -> Result<Vec<String>> {
        ensure!(
            settings.is_none() || self.format == Format::Pdf,
            "纸张和页面选项仅适用于 PDF 输出。"
        );
        let src = &self.source;
        ensure!(
            pdf_input.is_none() || super::ext(src) == "pdf",
            "页码和识别选项仅适用于 PDF 输入。"
        );
        let mut notes = vec![];
        let (buf, images) = if needs_import(src) {
            let mut imported = if let Some(options) = pdf_input {
                super::pdf::PdfSource::open(src)?.import(src, options)?
            } else {
                import(src)?
            };
            let images = imported.images(src)?;
            notes.append(&mut imported.notes);
            (Buffer::new(imported.text), images)
        } else {
            (
                storage::open(src)?.buffer,
                crate::assets::Images::new(storage::parent(src)),
            )
        };
        let base = images.resolver();
        let snippet = scope.select(buf)?;
        if let Some(settings) = settings {
            let mut result = super::pdf::compose(&snippet, base, settings)?;
            result.save(&self.target, self.expected)?;
            notes.append(&mut result.notes);
            return Ok(notes);
        }
        notes.extend(export_buffer(
            &snippet,
            base,
            &self.target,
            self.format,
            self.expected,
        )?);
        Ok(notes)
    }
}

/// Reserve distinct destinations. Existing names and other outputs in the
/// same queue are both protected, including case-only collisions on Windows.
pub fn plan(sources: &[PathBuf], folder: &Path, format: Format) -> Result<Vec<Job>> {
    ensure!(!sources.is_empty(), "没有选择可转换的文件。");
    ensure!(folder.is_dir(), "找不到目标文件夹。");
    let mut used = HashSet::new();
    let mut jobs = Vec::with_capacity(sources.len());
    for source in sources {
        let stem = source
            .file_stem()
            .context("无法获取文件名")?
            .to_string_lossy();
        let mut target = folder.join(format!("{stem}.{}", format.extension()));
        let mut suffix = 2;
        while target.try_exists()? || !used.insert(target.to_string_lossy().to_lowercase()) {
            target = folder.join(format!("{stem}-{suffix}.{}", format.extension()));
            suffix += 1;
        }
        jobs.push(Job::new(source.clone(), target, false)?);
    }
    Ok(jobs)
}

/// Direct children only. Do not follow directory links or walk another
/// project's tree when the user has requested a single folder.
pub fn inputs(dir: &Path) -> Result<Vec<PathBuf>> {
    ensure!(dir.is_dir(), "请选择输入文件夹。");
    let mut files = vec![];
    for entry in dir.read_dir()? {
        let entry = entry?;
        if !entry.file_type()?.is_file() {
            continue;
        }
        let path = entry.path();
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if !name.starts_with(['.', '~']) && supported(&path) {
            files.push(path);
        }
    }
    if files.is_empty() {
        bail!("此文件夹中没有支持的文档。");
    }
    files.sort();
    Ok(files)
}
