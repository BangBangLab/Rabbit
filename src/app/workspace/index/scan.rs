//! Stream text through a bounded window, preserving physical line and byte offsets.
use super::{Document, Preview, Source};
use anyhow::{Result, ensure};
use rabbit_markdown::storage::{self, Stamp};
use regex::bytes::{Regex, RegexBuilder};
use std::{
    fs::File,
    io::{self, Read},
    ops::Range,
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};

pub(super) const PAGE: usize = 128 * 1024;
const PAD: usize = 128;

pub(super) struct Needle {
    re: Regex,
    overlap: usize,
}
impl Needle {
    pub(super) fn new(text: &str, case: bool) -> Result<Self> {
        ensure!(
            text.len() <= 2048,
            tr!("搜索内容过长，请缩短到 2048 字节以内。")
        );
        let re = RegexBuilder::new(&regex::escape(text))
            .case_insensitive(!case)
            .build()?;
        Ok(Self {
            re,
            overlap: if case {
                text.len()
            } else {
                text.chars().count() * 4
            },
        })
    }

    pub(super) fn scan(
        &self,
        doc: &Document,
        limit: usize,
        cancel: &AtomicBool,
        chunk: &mut [u8],
    ) -> Result<(Vec<LineMatch>, bool)> {
        let mut scan = Scanner::new(self, limit, cancel);
        let outcome = if let Some(buf) = &doc.buf {
            buf.visit(0..buf.len(), |bytes| scan.feed(bytes))
                .map_err(anyhow::Error::from)
        } else if let Source::Disk(path, stamp) = &doc.source {
            scan.file(path, *stamp, chunk)
        } else {
            anyhow::bail!(tr!("已打开的文稿缺少快照。"))
        };
        // Hitting the row limit interrupts the reader with a complete prefix.
        if !scan.full {
            outcome?;
        }
        Ok(scan.finish())
    }
}

pub(super) struct LineMatch {
    pub(super) range: Range<usize>,
    pub(super) value: String,
    pub(super) preview: Preview,
}

struct Scanner<'a> {
    needle: &'a Needle,
    window: Vec<u8>,
    previous: Vec<u8>,
    base: usize,
    line: usize,
    matches: Vec<LineMatch>,
    limit: usize,
    full: bool,
    cancel: &'a AtomicBool,
}
impl<'a> Scanner<'a> {
    fn new(needle: &'a Needle, limit: usize, cancel: &'a AtomicBool) -> Self {
        Self {
            needle,
            window: Vec::new(),
            previous: Vec::new(),
            base: 0,
            line: 1,
            matches: vec![],
            limit,
            full: false,
            cancel,
        }
    }
    fn feed(&mut self, bytes: &[u8]) -> io::Result<()> {
        for chunk in bytes.chunks(PAGE) {
            if self.full || self.cancel.load(Ordering::Relaxed) {
                return Err(io::ErrorKind::Interrupted.into());
            }
            self.window.extend_from_slice(chunk);
            if self.window.len() >= PAGE {
                self.consume(false);
            }
        }
        Ok(())
    }
    fn consume(&mut self, last: bool) {
        let bytes = &self.window;
        // Consider only match starts that have enough space for any Unicode
        // case-fold variant and a right-hand preview, including across leaves.
        let end = if last {
            bytes.len()
        } else {
            bytes.len().saturating_sub(self.needle.overlap + PAD)
        };
        let mut counted = 0;
        let mut from = 0;
        while from < end {
            let Some(m) = self.needle.re.find_at(bytes, from) else {
                break;
            };
            if m.start() >= end {
                break;
            }
            self.line += memchr::memchr_iter(b'\n', &bytes[counted..m.start()]).count();
            counted = m.start();
            if self
                .matches
                .last()
                .is_none_or(|hit| hit.preview.line != self.line)
            {
                if self.matches.len() >= self.limit {
                    self.full = true;
                    return;
                }
                let mut left = Vec::with_capacity(PAD);
                if m.start() < PAD {
                    left.extend_from_slice(
                        &self.previous[self.previous.len().saturating_sub(PAD - m.start())..],
                    );
                }
                left.extend_from_slice(&bytes[m.start().saturating_sub(PAD)..m.start()]);
                let right = &bytes[m.end()..(m.end() + PAD).min(bytes.len())];
                let left = left.rsplit(|&b| b == b'\n').next().unwrap_or_default();
                let right = right
                    .split(|&b| b == b'\n' || b == b'\r')
                    .next()
                    .unwrap_or_default();
                let left = String::from_utf8_lossy(left);
                let right = String::from_utf8_lossy(right);
                let prefix = left
                    .trim_start_matches(['\u{fffd}', ' ', '\t'])
                    .replace('\t', " ");
                let start = prefix
                    .char_indices()
                    .rev()
                    .nth(23)
                    .map(|(i, _)| i)
                    .unwrap_or(0);
                let before = if start > 0 {
                    format!("…{}", &prefix[start..])
                } else {
                    prefix
                };
                let after = right
                    .trim_end_matches(['\u{fffd}', ' ', '\t'])
                    .replace('\t', " ");
                self.matches.push(LineMatch {
                    range: self.base + m.start()..self.base + m.end(),
                    value: String::from_utf8_lossy(m.as_bytes()).into_owned(),
                    preview: Preview {
                        line: self.line,
                        before,
                        after,
                    },
                });
            }
            // Only the first occurrence on a physical line gets a row.
            let Some(newline) = memchr::memchr(b'\n', &bytes[m.end()..end.max(m.end())]) else {
                break;
            };
            from = m.end() + newline + 1;
        }
        self.line += memchr::memchr_iter(b'\n', &bytes[counted..end]).count();
        self.base += end;
        if !last {
            self.previous.clear();
            self.previous
                .extend_from_slice(&bytes[end.saturating_sub(PAD)..end]);
            self.window.drain(..end);
        }
    }
    fn finish(mut self) -> (Vec<LineMatch>, bool) {
        if !self.full && !self.cancel.load(Ordering::Relaxed) {
            self.consume(true);
        }
        (self.matches, self.full)
    }
    fn file(&mut self, path: &Path, stamp: Stamp, chunk: &mut [u8]) -> Result<()> {
        // Decode short or legacy-encoded files by the same rules as the
        // editor. Large UTF-8 files stream with a bounded lookahead.
        let mut f = File::open(path)?;
        ensure!(Stamp::from(f.metadata()?) == stamp, tr!("文件已改变"));
        let first = chunk.len().min(usize::try_from(stamp.len)?);
        f.read_exact(&mut chunk[..first])?;
        let bytes = &chunk[..first];
        if stamp.len < storage::PAGED_FROM as u64 {
            let mut data = bytes.to_vec();
            data.resize(stamp.len as usize, 0);
            f.read_exact(&mut data[first..])?;
            let text = storage::decode(&data)?.0;
            return Ok(self.feed(text.as_bytes())?);
        }
        if bytes.starts_with(&[0xff, 0xfe])
            || bytes.starts_with(&[0xfe, 0xff])
            || std::str::from_utf8(bytes).is_err_and(|e| e.error_len().is_some())
        {
            drop(f);
            let mut streamed = false;
            let doc = storage::open_progress(path, None, |page| {
                streamed = true;
                self.feed(page.text.as_bytes())
            })?;
            ensure!(doc.stamp == stamp, tr!("文件已改变"));
            if !streamed {
                doc.buffer.visit(0..doc.buffer.len(), |b| self.feed(b))?;
            }
            return Ok(());
        }
        ensure!(!bytes.contains(&0), tr!("文件含有二进制数据"));
        self.feed(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(bytes))?;
        while !self.full {
            let n = f.read(chunk)?;
            if n == 0 {
                break;
            }
            self.feed(&chunk[..n])?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn unicode_at_boundaries_and_one_hit_per_line() -> Result<()> {
        let needle = Needle::new("中文Rabbit", false)?;
        for gap in [
            0usize, 1, 2, 3, 4, 7, 31, 125, 129, 140, 146, 167, 172, 188, 512, 4097,
        ] {
            let mut body = format!("首行\r\n{}", "x".repeat(PAGE - gap));
            let one = body.len();
            body.push_str("中文RABBIT 和 中文Rabbit。");
            body.push_str(&"又".repeat(PAGE));
            body.push_str("\n中文Rabbit\r\n\n末行 中文rabbit");
            let cancel = AtomicBool::new(false);
            let mut scan = Scanner::new(&needle, 30, &cancel);
            for chunk in body.as_bytes().chunks(4096) {
                scan.feed(chunk)?;
            }
            let (list, cap) = scan.finish();
            assert!(!cap);
            assert_eq!(
                list.iter().map(|m| m.preview.line).collect::<Vec<_>>(),
                [2, 3, 5],
                "{gap}"
            );
            assert_eq!(list[0].range.start, one);
            assert_eq!(list[0].value, "中文RABBIT");
            assert!(list[0].preview.after.starts_with(" 和 中文Rabbit。"));
            assert_eq!(list[2].preview.before, "末行 ");
            for m in list {
                assert_eq!(body[m.range], m.value);
            }
        }
        Ok(())
    }
}
