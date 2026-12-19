//! Local document I/O. Imports never become the save target. Normal saves
//! preserve the file's BOM, encoding and line endings, and replace atomically.
use crate::buffer::Buffer;
use anyhow::{Context, Result, bail};
use std::fs::{self, File, Metadata};
use std::io::{BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::time::SystemTime;
use tempfile::NamedTempFile;

pub const PAGED_FROM: usize = 2 * 1024 * 1024;

#[derive(Copy, Clone, PartialEq, Eq, Debug, Default, serde::Serialize, serde::Deserialize)]
pub enum Encoding {
    #[default]
    Utf8,
    Utf8Bom,
    Utf16Le,
    Utf16Be,
    Utf16LeRaw,
    Utf16BeRaw,
    Gb18030,
}
impl Encoding {
    pub const READ_OPTIONS: [Self; 4] = [Self::Utf8, Self::Gb18030, Self::Utf16Le, Self::Utf16Be];
    pub const WRITE_OPTIONS: [Self; 7] = [
        Self::Utf8,
        Self::Utf8Bom,
        Self::Gb18030,
        Self::Utf16Le,
        Self::Utf16Be,
        Self::Utf16LeRaw,
        Self::Utf16BeRaw,
    ];
    pub fn name(self) -> &'static str {
        match self {
            Self::Utf8 => "UTF-8",
            Self::Utf8Bom => "UTF-8 BOM",
            Self::Utf16Le => "UTF-16 LE",
            Self::Utf16Be => "UTF-16 BE",
            Self::Utf16LeRaw => "UTF-16 LE (无 BOM)",
            Self::Utf16BeRaw => "UTF-16 BE (无 BOM)",
            Self::Gb18030 => "GB18030",
        }
    }
    fn codec(self) -> &'static encoding_rs::Encoding {
        match self {
            Self::Utf8 | Self::Utf8Bom => encoding_rs::UTF_8,
            Self::Utf16Le | Self::Utf16LeRaw => encoding_rs::UTF_16LE,
            Self::Utf16Be | Self::Utf16BeRaw => encoding_rs::UTF_16BE,
            Self::Gb18030 => encoding_rs::GB18030,
        }
    }
    fn without_bom(self) -> Self {
        match self {
            Self::Utf8Bom => Self::Utf8,
            Self::Utf16Le => Self::Utf16LeRaw,
            Self::Utf16Be => Self::Utf16BeRaw,
            other => other,
        }
    }
    fn write(self, buffer: &Buffer, w: &mut dyn Write) -> Result<()> {
        match self {
            Self::Utf8 | Self::Utf8Bom => {
                if self == Self::Utf8Bom {
                    w.write_all(b"\xef\xbb\xbf")?;
                }
                buffer.write_to(w)?;
            }
            enc => {
                match enc {
                    Self::Utf16Le => w.write_all(b"\xff\xfe")?,
                    Self::Utf16Be => w.write_all(b"\xfe\xff")?,
                    _ => (),
                }
                buffer.write_legacy(enc.codec(), w).with_context(|| {
                    format!("无法完整写入 {}，请检查文件或另存为 UTF-8。", enc.name())
                })?;
            }
        }
        Ok(())
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash, serde::Serialize, serde::Deserialize)]
pub struct Stamp {
    pub len: u64,
    pub modified: Option<SystemTime>,
}
impl From<Metadata> for Stamp {
    fn from(m: Metadata) -> Self {
        Self {
            len: m.len(),
            modified: m.modified().ok(),
        }
    }
}
impl Stamp {
    pub fn read(path: &Path) -> Option<Self> {
        fs::metadata(path).ok().map(Self::from)
    }
}

pub struct Opened {
    pub buffer: Buffer,
    pub stamp: Stamp,
    pub encoding: Encoding,
    pub newline: &'static str,
}
/// Treat an unambiguous BOM as authoritative. The same file must decode
/// identically for quick open, workspace matches and recovered drafts.
fn detect(bytes: &[u8], requested: Option<Encoding>, partial: bool) -> Result<(Encoding, usize)> {
    for (bom, kind) in [
        (&b"\xef\xbb\xbf"[..], Encoding::Utf8Bom),
        (&b"\xff\xfe"[..], Encoding::Utf16Le),
        (&b"\xfe\xff"[..], Encoding::Utf16Be),
    ] {
        if bytes.starts_with(bom) {
            if requested.is_some_and(|enc| enc.codec() != kind.codec()) {
                bail!("文件头标明编码为 {}。", kind.name());
            }
            return Ok((kind, bom.len()));
        }
    }
    if let Some(enc) = requested {
        return Ok((enc.without_bom(), 0));
    }
    if bytes.contains(&0) {
        bail!("检测到二进制数据。如果这是无 BOM 的 UTF-16 文稿，请使用「指定编码打开」。");
    }
    let valid = std::str::from_utf8(bytes)
        .err()
        .is_none_or(|e| partial && e.error_len().is_none());
    Ok((
        if valid {
            Encoding::Utf8
        } else {
            Encoding::Gb18030
        },
        0,
    ))
}
fn decode_as(bytes: &[u8], requested: Option<Encoding>) -> Result<(String, Encoding)> {
    let (encoding, skip) = detect(bytes, requested, false)?;
    let text = encoding
        .codec()
        .decode_without_bom_handling_and_without_replacement(&bytes[skip..])
        .with_context(|| format!("无法完整解码 {} 文稿，请检查编码。", encoding.name()))?;
    if text.contains('\0') {
        bail!("检测到二进制数据，请使用支持的文档类型。");
    }
    Ok((text.into_owned(), encoding))
}
pub fn decode(bytes: &[u8]) -> Result<(String, Encoding)> {
    decode_as(bytes, None)
}

pub fn line_ending(data: &[u8]) -> &'static str {
    if memchr::memchr(b'\n', data).is_some_and(|i| i > 0 && data[i - 1] == b'\r') {
        "\r\n"
    } else {
        "\n"
    }
}

pub fn open(path: &Path) -> Result<Opened> {
    open_progress(path, None, |_| Ok(()))
}

/// A physical page of a large transcoded document, emitted during the
/// single indexing pass. No callbacks are needed on the fast UTF-8 path.
pub struct DecodedPage<'a> {
    pub encoding: Encoding,
    pub stamp: Stamp,
    pub bytes_read: usize,
    pub text: &'a str,
}

/// Collect a short, editable prefix of a legacy-encoded document. Prefer
/// a complete line and never cut between the CR and LF of a line ending.
#[derive(Default)]
pub struct Preview {
    text: String,
    sent: bool,
}
impl Preview {
    pub fn capture(&mut self, page: &DecodedPage<'_>) -> Option<Opened> {
        if self.sent || page.stamp.len < 16 * 1024 * 1024 {
            return None;
        }
        self.text.push_str(page.text);
        if self.text.len() < 128 * 1024 {
            return None;
        }
        self.sent = true;
        let mut text = std::mem::take(&mut self.text);
        if let Some(last) = text.rfind('\n').filter(|&at| at >= 64 * 1024) {
            text.truncate(last + 1);
        } else if text.ends_with('\r') {
            text.pop();
        }
        Some(Opened {
            newline: line_ending(text.as_bytes()),
            buffer: Buffer::new(text),
            stamp: page.stamp,
            encoding: page.encoding,
        })
    }
}

pub fn open_progress(
    path: &Path,
    requested: Option<Encoding>,
    mut update: impl FnMut(DecodedPage<'_>) -> std::io::Result<()>,
) -> Result<Opened> {
    let mut opts = File::options();
    opts.read(true);
    // Permit other readers and atomic replacement, while keeping a mapped
    // source stable against in-place truncation by another editor.
    #[cfg(windows)]
    if fs::metadata(path).is_ok_and(|m| m.len() >= PAGED_FROM as u64) {
        use std::os::windows::fs::OpenOptionsExt;
        opts.share_mode(0x1 | 0x4);
    }
    let mut file = opts
        .open(path)
        .with_context(|| format!("无法打开 {}", path.display()))?;
    let meta = file.metadata()?;
    if !meta.is_file() {
        bail!("请选择一个文件。");
    }
    let stamp = Stamp::from(meta);
    let len = usize::try_from(stamp.len).context("文件过大，请使用 64 位版 Rabbit 打开。")?;
    let mut data = vec![0; len.min(64 * 1024 + 8)];
    file.read_exact(&mut data)?;
    if len < PAGED_FROM {
        file.read_to_end(&mut data)?;
        let (text, encoding) = decode_as(&data, requested)?;
        let newline = line_ending(text.as_bytes());
        return Ok(Opened {
            buffer: Buffer::new(text),
            stamp,
            encoding,
            newline,
        });
    }
    let (encoding, skip) = detect(&data, requested, true)?;
    let (buffer, newline) = if encoding.codec() == encoding_rs::UTF_8 {
        if data.contains(&0) || std::str::from_utf8(&data).is_err_and(|e| e.error_len().is_some()) {
            bail!("文件开头含有无效的 UTF-8 或二进制数据。");
        }
        (
            Buffer::from_file(file, skip as u64, len - skip)?,
            line_ending(&data),
        )
    } else {
        let mut newline = None;
        let mut cr = false;
        let buffer = Buffer::from_encoded_file(
            file,
            skip as u64,
            len - skip,
            encoding.codec(),
            |done, text| {
                if newline.is_none() {
                    if let Some(i) = memchr::memchr(b'\n', text.as_bytes()) {
                        let preceded = if i == 0 {
                            cr
                        } else {
                            text.as_bytes()[i - 1] == b'\r'
                        };
                        newline = Some(if preceded { "\r\n" } else { "\n" });
                    }
                    cr = text.ends_with('\r');
                }
                update(DecodedPage {
                    encoding,
                    stamp,
                    bytes_read: done + skip,
                    text,
                })
            },
        )
        .with_context(|| format!("未能完整读取 {} 文稿 {}", encoding.name(), path.display()))?;
        (buffer, newline.unwrap_or("\n"))
    };
    Ok(Opened {
        buffer,
        stamp,
        encoding,
        newline,
    })
}

/// Commit a new file only when the destination is still absent (None), or
/// replace the exact version the caller checked (Some). A concurrently
/// created destination is protected even after the temporary file is synced.
pub fn atomic_write(
    path: &Path,
    expected: Option<Stamp>,
    write: impl FnOnce(&mut dyn Write) -> Result<()>,
) -> Result<Stamp> {
    atomic_stream(path, expected, |stream| write(stream))
}

/// ZIP encoders also seek back to fill entry sizes. They use the exact same
/// durable publication and no-clobber checks as other document writers.
pub(crate) fn atomic_stream(
    path: &Path,
    expected: Option<Stamp>,
    write: impl FnOnce(&mut BufWriter<&mut File>) -> Result<()>,
) -> Result<Stamp> {
    let dir = parent(path);
    let mut temp = NamedTempFile::new_in(dir).context("无法在目标目录创建临时文件")?;
    {
        let mut writer = BufWriter::with_capacity(256 * 1024, temp.as_file_mut());
        write(&mut writer)?;
        writer.flush()?;
    }
    temp.as_file().sync_all()?;
    if let Some(stamp) = expected {
        if Stamp::read(path) != Some(stamp) {
            bail!("磁盘上的文件已变化。为保护两个版本，请使用「另存为」。");
        }
        let perm = fs::metadata(path)?.permissions();
        if perm.readonly() {
            bail!("文件只读，请另存为新文件。");
        }
        temp.as_file().set_permissions(perm)?;
    }
    if expected.is_none() {
        temp.persist_noclobber(path)
            .context("目标文件已存在或无法创建，请更换文件名")?;
    } else if let Err(e) = temp.persist(path) {
        // On Windows MoveFileEx can reject a destination that still has
        // shared readers. std::fs::rename can also use POSIX rename semantics.
        let tmp = tempfile::TempPath::try_from_path(e.file.into_temp_path().keep()?)?;
        fs::rename(&tmp, path).context("无法替换目标文件，请检查权限和占用状态")?;
    }
    Ok(Stamp::from(fs::metadata(path)?))
}
pub fn save(path: &Path, buf: &Buffer, enc: Encoding, expected: Option<Stamp>) -> Result<Stamp> {
    if buf.failed() {
        bail!("原始文件读取失败，已停止保存，防止丢失内容。");
    }
    if buf.bad_encoding() {
        bail!("文档包含无效的 UTF-8 或二进制数据。请先将原文档转换为 UTF-8。");
    }
    atomic_write(path, expected, |w| enc.write(buf, w))
}
pub fn parent(path: &Path) -> &Path {
    path.parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
}
pub fn config_dir() -> PathBuf {
    #[cfg(target_os = "macos")]
    if let Some(home) = std::env::var_os("HOME") {
        return PathBuf::from(home).join("Library/Application Support/RabbitMarkdown");
    }
    std::env::var_os("APPDATA")
        .or_else(|| std::env::var_os("XDG_CONFIG_HOME"))
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|x| PathBuf::from(x).join(".config")))
        .unwrap_or_else(std::env::temp_dir)
        .join("RabbitMarkdown")
}
