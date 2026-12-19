//! A standard ZIP containing the original UTF-8 Markdown and only selected
//! local images. The plan is shared by the confirmation dialog and CLI.
mod files;
use super::{Images, links};
use crate::{
    buffer::Buffer,
    media,
    storage::{self, Stamp},
};
use anyhow::{Context, Result, ensure};
use files::Checked;
use std::{
    collections::HashMap,
    io::{self, Write},
    path::Path,
};
use zip::{CompressionMethod, ZipWriter, write::SimpleFileOptions};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Scanning(usize, usize),
    Checking(usize, usize),
    Writing(u64, u64),
    Publishing,
}

struct Local {
    file: Checked,
    selected: bool,
}
pub struct Item {
    name: String,
    state: Result<Local, String>,
}
impl Item {
    pub fn name(&self) -> &str {
        &self.name
    }
    pub fn problem(&self) -> Option<&str> {
        self.state.as_ref().err().map(String::as_str)
    }
    pub fn size(&self) -> u64 {
        self.state.as_ref().map_or(0, |f| f.file.stamp.len)
    }
    pub fn selected(&self) -> bool {
        self.state.as_ref().is_ok_and(|f| f.selected)
    }
}

/// Identifies one checked image without exposing its filesystem path in
/// the UI. Background thumbnail decoding repeats the same checks as writing.
#[derive(Clone, PartialEq, Eq, Hash)]
pub struct Preview {
    root: std::path::PathBuf,
    name: String,
    file: Checked,
}
impl Preview {
    pub fn thumbnail(&self) -> Result<media::Artwork> {
        let data = self.file.content(&self.root, &self.name)?;
        let art = media::decode_picture(&data)?;
        if art.width.max(art.height) <= 112 {
            return Ok(art);
        }
        let pixels = image::RgbaImage::from_raw(art.width, art.height, art.pixels)
            .context("缩略图读取失败")?;
        Ok(media::from_image(
            image::DynamicImage::ImageRgba8(pixels).thumbnail(112, 112),
        ))
    }
}
pub struct Plan {
    document: String,
    buf: Buffer,
    images: Images,
    items: Vec<Item>,
    count: usize,
    available: usize,
    bytes: u64,
}
impl Plan {
    pub fn inspect(
        buf: Buffer,
        images: Images,
        name: &str,
        report: impl Fn(Step) -> Result<()>,
    ) -> Result<Self> {
        let stem = Path::new(name)
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or_default();
        let document =
            if media::portable_component(stem) && !stem.starts_with('.') && stem.len() <= 240 {
                format!("{stem}.md")
            } else {
                "文稿.md".to_owned()
            };
        let urls = links::collect(&buf, links::Kind::Pictures, |at| {
            report(Step::Scanning(at, buf.len()))
        })?;
        let total = urls.len();
        let mut seen = HashMap::new();
        let mut items = Vec::with_capacity(total);
        let mut bytes = buf.len() as u64;
        let mut count = 0;
        for (index, url) in urls.into_iter().enumerate() {
            report(Step::Checking(index + 1, total))?;
            let relative = match media::relative_image(&url) {
                Ok(s) => s,
                Err(e) => {
                    let label = url.split(['?', '#']).next().unwrap_or_default();
                    items.push(Item {
                        name: label.to_owned(),
                        state: Err(e.to_string()),
                    });
                    continue;
                }
            };
            let key = relative.to_lowercase();
            if let Some(existing) = seen.get(&key) {
                if existing == &relative {
                    continue;
                }
                items.push(Item {
                    name: relative,
                    state: Err("与其他配图文件名仅大小写不同".into()),
                });
                continue;
            }
            seen.insert(key, relative.clone());
            let root = images.resolver().directory(&relative);
            let state = if relative.len() > 4096
                || relative.split('/').any(|p| p.len() > 255)
                || relative
                    .split('/')
                    .next()
                    .is_some_and(|s| s.eq_ignore_ascii_case(&document))
            {
                Err("文件路径过长或与文稿重名".into())
            } else {
                Checked::inspect(root, &relative)
                    .map(|file| {
                        count += 1;
                        bytes += file.stamp.len;
                        Local {
                            file,
                            selected: true,
                        }
                    })
                    .map_err(|e| e.to_string())
            };
            items.push(Item {
                name: relative,
                state,
            });
        }
        items.sort_by_key(|item| item.problem().is_some());
        Ok(Self {
            document,
            buf,
            available: count,
            images,
            items,
            count,
            bytes,
        })
    }
    pub fn document(&self) -> &str {
        &self.document
    }
    pub fn document_size(&self) -> usize {
        self.buf.len()
    }
    pub fn preview(&self, index: usize) -> Option<Preview> {
        let item = self.items.get(index)?;
        let file = item.state.as_ref().ok()?.file;
        Some(Preview {
            root: self.images.resolver().directory(&item.name).to_owned(),
            name: item.name.clone(),
            file,
        })
    }
    pub fn items(&self) -> &[Item] {
        &self.items
    }
    pub fn available(&self) -> usize {
        self.available
    }
    pub fn count(&self) -> usize {
        self.count
    }
    pub fn bytes(&self) -> u64 {
        self.bytes
    }
    pub fn select(&mut self, index: usize, value: bool) {
        if let Some(Item {
            state: Ok(local), ..
        }) = self.items.get_mut(index)
            && local.selected != value
        {
            local.selected = value;
            if value {
                self.count += 1;
                self.bytes += local.file.stamp.len;
            } else {
                self.count -= 1;
                self.bytes -= local.file.stamp.len;
            }
        }
    }
    pub fn write(
        &self,
        dest: &Path,
        expected: Option<Stamp>,
        report: impl Fn(Step) -> Result<()>,
    ) -> Result<Stamp> {
        ensure!(
            dest.extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("zip")),
            "请选择 .zip 文件。"
        );
        ensure!(self.buf.writable(), "原文稿读取失败，已停止打包。");
        report(Step::Writing(0, self.bytes))?;
        storage::atomic_stream(dest, expected, |out| {
            let mut zip = ZipWriter::new(out);
            let options = SimpleFileOptions::default()
                .compression_method(CompressionMethod::Deflated)
                .compression_level(Some(2))
                .large_file(self.buf.len() >= u32::MAX as usize);
            zip.start_file(&self.document, options)?;
            let mut stream = ProgressWriter {
                zip: &mut zip,
                report,
                written: 0,
                total: self.bytes,
            };
            self.buf.write_to(&mut stream)?;
            for item in &self.items {
                let Ok(source) = &item.state else { continue };
                if !source.selected {
                    continue;
                }
                let data = source
                    .file
                    .content(self.images.resolver().directory(&item.name), &item.name)
                    .with_context(|| format!("无法打包 {}", item.name))?;
                let options =
                    SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
                stream.zip.start_file(&item.name, options)?;
                stream.write_all(&data)?;
            }
            ensure!(
                self.buf.writable() && stream.written == self.bytes,
                "打包期间文稿内容不可用。"
            );
            (stream.report)(Step::Publishing)?;
            zip.finish()?;
            Ok(())
        })
    }
}

struct ProgressWriter<'a, W, F> {
    zip: &'a mut W,
    report: F,
    written: u64,
    total: u64,
}
impl<W: Write, F: Fn(Step) -> Result<()>> Write for ProgressWriter<'_, W, F> {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        let n = self.zip.write(&data[..data.len().min(256 * 1024)])?;
        self.written += n as u64;
        (self.report)(Step::Writing(self.written, self.total)).map_err(io::Error::other)?;
        Ok(n)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.zip.flush()
    }
}
