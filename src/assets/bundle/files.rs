//! Files included in a portable ZIP must have portable paths and be actual
//! images. Verify each selection again at export, including directory links.
use crate::{media, storage::Stamp};
use anyhow::{Context, Result, ensure};
use std::{
    fs::{self, File},
    hash::{DefaultHasher, Hasher},
    io::{Cursor, Read},
    path::Path,
};

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) struct Checked {
    pub stamp: Stamp,
    fingerprint: u64,
}

fn direct(meta: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const REPARSE_POINT: u32 = 0x400;
        if meta.file_attributes() & REPARSE_POINT != 0 {
            return false;
        }
    }
    !meta.file_type().is_symlink()
}

fn valid_image(name: &str, data: &[u8]) -> Result<()> {
    let extension = Path::new(name)
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    if extension == "svg" {
        let raw = std::str::from_utf8(data).context("SVG 文字编码无效")?;
        let doc = roxmltree::Document::parse(raw).context("无法读取 SVG 结构")?;
        ensure!(
            doc.root_element().tag_name().name() == "svg",
            "不是 SVG 图片"
        );
        for node in doc.descendants().filter(|n| n.is_element()) {
            ensure!(
                !matches!(
                    node.tag_name().name().to_ascii_lowercase().as_str(),
                    "script" | "foreignobject" | "iframe" | "object" | "embed"
                ),
                "不打包带有活动内容的 SVG"
            );
            for attribute in node.attributes() {
                let key = attribute.name().to_ascii_lowercase();
                ensure!(
                    !key.starts_with("on")
                        && !(key == "href" && !attribute.value().trim().starts_with('#')),
                    "不打包带有事件或外部引用的 SVG"
                );
            }
        }
        return Ok(());
    }
    let fmt = image::guess_format(data).context("图片格式无法识别")?;
    ensure!(
        matches!(
            fmt,
            image::ImageFormat::Png
                | image::ImageFormat::Jpeg
                | image::ImageFormat::Gif
                | image::ImageFormat::WebP
                | image::ImageFormat::Bmp
                | image::ImageFormat::Ico
                | image::ImageFormat::Tiff
        ) && image::ImageFormat::from_extension(&extension) == Some(fmt),
        "不是支持的图片，或内容与扩展名不符"
    );
    let (w, h) = image::ImageReader::with_format(Cursor::new(data), fmt)
        .into_dimensions()
        .context("图片头部无效")?;
    ensure!(w > 0 && h > 0, "图片尺寸无效");
    Ok(())
}

fn read(root: &Path, relative: &str) -> Result<(Stamp, Vec<u8>)> {
    ensure!(
        !root.as_os_str().is_empty(),
        "请先把文稿保存在配图所在的文件夹"
    );
    let base = root.canonicalize().context("文稿所在目录不可用")?;
    let mut path = base.clone();
    for part in relative.split('/') {
        ensure!(
            media::portable_component(part) && !part.starts_with('.'),
            "不打包隐藏文件或非标准路径"
        );
        path.push(part);
        let meta = path.symlink_metadata().context("找不到配图")?;
        ensure!(direct(&meta), "不打包指向其他位置的文件或文件夹链接");
    }
    let path = path.canonicalize().context("找不到配图")?;
    ensure!(path.starts_with(&base), "配图位于文稿目录之外");
    let file = File::open(&path).context("无法读取配图")?;
    let meta = file.metadata()?;
    ensure!(
        meta.is_file() && meta.len() <= media::MAX_PICTURE,
        "不是文件或图片大于 32 MiB"
    );
    let stamp = Stamp::from(meta);
    let mut bytes = Vec::with_capacity(stamp.len as usize);
    file.take(media::MAX_PICTURE + 1).read_to_end(&mut bytes)?;
    ensure!(
        stamp.len == bytes.len() as u64 && Stamp::read(&path) == Some(stamp),
        "配图在读取期间发生变化"
    );
    Ok((stamp, bytes))
}

// The hash is only for detecting accidental edits during the confirmation
// dialog. File type, containment and link checks are performed on every read.
fn fingerprint(data: &[u8]) -> u64 {
    let mut hash = DefaultHasher::new();
    hash.write(data);
    hash.finish()
}
impl Checked {
    pub(super) fn inspect(root: &Path, relative: &str) -> Result<Self> {
        let (stamp, data) = read(root, relative)?;
        valid_image(relative, &data)?;
        Ok(Self {
            stamp,
            fingerprint: fingerprint(&data),
        })
    }
    pub(super) fn content(self, root: &Path, relative: &str) -> Result<Vec<u8>> {
        let (stamp, data) = read(root, relative)?;
        ensure!(
            stamp == self.stamp && self.fingerprint == fingerprint(&data),
            "配图已变化，请重新打包。"
        );
        Ok(data)
    }
}
