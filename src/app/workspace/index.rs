//! Short-lived local search. No database or file watcher. Only descend into
//! the folder explicitly chosen by the writer. Do not traverse links, Windows
//! junctions, build output, hidden entries or imported image directories.
use anyhow::{Context, Result, ensure};
use rabbit_markdown::{
    buffer::Buffer,
    convert,
    storage::{self, Stamp},
};
use regex::bytes::{Regex, RegexBuilder};
use std::{
    collections::HashMap,
    fs::{self, File},
    io::{self, Read},
    ops::Range,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};

const PAGE: usize = 128 * 1024;
const PAD: usize = 128;
const MAX_FILES: usize = 100_000;
const MAX_ROWS: usize = 2000;
const PER_FILE: usize = 120;

pub(super) struct Snapshot {
    pub id: u64,
    pub revision: u64,
    pub title: String,
    pub path: Option<PathBuf>,
    pub buf: Buffer,
    pub dirty: bool,
}
#[derive(Clone, Debug)]
pub(in crate::app) enum Source {
    Open { id: u64, revision: u64 },
    Disk(PathBuf, Stamp),
}
#[derive(Clone, Debug)]
pub(in crate::app) struct Location {
    pub source: Source,
    pub found: Option<(Range<usize>, String)>,
}
#[derive(Clone, Debug)]
pub(super) struct Item {
    pub location: Location,
    pub title: String,
    pub folder: String,
    pub edited: bool,
    pub preview: Option<Preview>,
}
#[derive(Clone, Debug)]
pub(super) struct Preview {
    pub line: usize,
    pub before: String,
    pub after: String,
}
#[derive(Clone, Copy, Default, Debug)]
pub(super) struct Stats {
    pub files: usize,
    pub hits: usize,
    pub skipped: usize,
    pub capped: bool,
    pub truncated: bool,
}
pub(super) enum Update {
    Rows(Vec<Item>, Stats),
    Done(Stats),
    Error(String),
}
pub(super) struct Request {
    pub root: Option<PathBuf>,
    pub snapshots: Vec<Snapshot>,
    pub query: String,
    pub content: bool,
    pub case: bool,
}
struct Needle {
    re: Regex,
    overlap: usize,
}
impl Needle {
    fn new(text: &str, case: bool) -> Result<Self> {
        ensure!(text.len() <= 2048, "搜索内容过长，请缩短到 2048 字节以内。");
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
}
struct LineMatch {
    range: Range<usize>,
    value: String,
    preview: Preview,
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
        ensure!(Stamp::from(f.metadata()?) == stamp, "文件已改变");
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
            ensure!(doc.stamp == stamp, "文件已改变");
            if !streamed {
                doc.buffer.visit(0..doc.buffer.len(), |b| self.feed(b))?;
            }
            return Ok(());
        }
        ensure!(!bytes.contains(&0), "文件含有二进制数据");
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
fn path_label(path: &Path, root: Option<&Path>) -> String {
    let path = root
        .and_then(|base| path.strip_prefix(base).ok())
        .unwrap_or(path);
    let folder = path.parent().unwrap_or(Path::new("")).to_string_lossy();
    folder.replace('\\', "/")
}
fn score(title: &str, folder: &str, q: &str) -> Option<usize> {
    if q.is_empty() {
        return Some(0);
    }
    let title = title.to_lowercase();
    if title == q || title.strip_suffix(".md") == Some(q) {
        return Some(0);
    }
    if title.starts_with(q) {
        return Some(1);
    }
    if title.contains(q) {
        return Some(2);
    }
    let path = format!("{}/{title}", folder.to_lowercase());
    q.split_whitespace().all(|s| path.contains(s)).then_some(3)
}
struct Document {
    source: Source,
    title: String,
    folder: String,
    edited: bool,
    buf: Option<Buffer>,
}
impl Document {
    fn open(s: Snapshot, root: Option<&Path>) -> Self {
        Self {
            source: Source::Open {
                id: s.id,
                revision: s.revision,
            },
            title: s.title,
            folder: s
                .path
                .as_deref()
                .map(|p| path_label(p, root))
                .unwrap_or_default(),
            edited: s.dirty,
            buf: Some(s.buf),
        }
    }
}
struct Search<'a, F> {
    needle: Option<Needle>,
    path_query: String,
    ranked: Vec<(usize, Item)>,
    batch: Vec<Item>,
    stats: Stats,
    chunk: Vec<u8>,
    cancel: &'a AtomicBool,
    emit: F,
    last: Instant,
}
impl<F: FnMut(Update)> Search<'_, F> {
    fn stop(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
            || self.stats.files >= MAX_FILES
            || self.needle.is_some() && self.stats.hits >= MAX_ROWS
    }
    fn trim(&mut self) {
        self.ranked.sort_by(|a, b| {
            a.0.cmp(&b.0)
                .then_with(|| a.1.title.cmp(&b.1.title))
                .then_with(|| a.1.folder.cmp(&b.1.folder))
        });
        if self.ranked.len() > MAX_ROWS {
            self.ranked.truncate(MAX_ROWS);
            self.stats.capped = true;
        }
    }
    fn flush(&mut self) {
        (self.emit)(Update::Rows(std::mem::take(&mut self.batch), self.stats));
        self.last = Instant::now();
    }
    fn visit(&mut self, doc: Document) {
        self.stats.files += 1;
        if let Some(needle) = &self.needle {
            let mut scan = Scanner::new(
                needle,
                PER_FILE.min(MAX_ROWS - self.stats.hits),
                self.cancel,
            );
            let outcome = if let Some(buf) = &doc.buf {
                buf.visit(0..buf.len(), |s| scan.feed(s))
                    .map_err(anyhow::Error::from)
            } else if let Source::Disk(path, stamp) = &doc.source {
                scan.file(path, *stamp, &mut self.chunk)
            } else {
                return;
            };
            if outcome.is_err() && !scan.full {
                if !self.stop() {
                    self.stats.skipped += 1;
                }
            } else {
                let (hits, capped) = scan.finish();
                self.stats.capped |= capped;
                self.stats.hits += hits.len();
                for hit in hits {
                    self.batch.push(Item {
                        title: doc.title.clone(),
                        folder: doc.folder.clone(),
                        edited: doc.edited,
                        location: Location {
                            source: doc.source.clone(),
                            found: Some((hit.range, hit.value)),
                        },
                        preview: Some(hit.preview),
                    });
                }
            }
        } else if let Some(rank) = score(&doc.title, &doc.folder, &self.path_query) {
            self.stats.hits += 1;
            self.ranked.push((
                rank,
                Item {
                    location: Location {
                        source: doc.source,
                        found: None,
                    },
                    title: doc.title,
                    folder: doc.folder,
                    edited: doc.edited,
                    preview: None,
                },
            ));
            if self.ranked.len() >= 2 * MAX_ROWS {
                self.trim();
            }
        }
        if self.batch.len() >= 64 || self.last.elapsed() > Duration::from_millis(90) {
            self.flush();
        }
    }
}
pub(super) fn run(req: Request, cancel: &AtomicBool, emit: impl FnMut(Update)) -> Result<()> {
    let Request {
        root,
        snapshots,
        query,
        content,
        case,
    } = req;
    let needle = (content && !query.is_empty())
        .then(|| Needle::new(&query, case))
        .transpose()?;
    let mut search = Search {
        needle,
        path_query: query.trim().replace('\\', "/").to_lowercase(),
        ranked: vec![],
        batch: vec![],
        stats: Stats::default(),
        chunk: vec![0; PAGE],
        cancel,
        emit,
        last: Instant::now(),
    };
    if let Some(root) = root {
        ensure!(root.is_dir(), "文件夹已移动或无法读取，请重新选择。");
        let mut open = snapshots
            .into_iter()
            .filter_map(|e| Some((key(e.path.as_ref()?), e)))
            .collect::<HashMap<_, _>>();
        let mut stack = vec![(root.clone(), 0)];
        let mut entries = 0;
        'walk: while let Some((dir, depth)) = stack.pop() {
            if search.stop() {
                search.stats.truncated = true;
                break;
            }
            let list = match fs::read_dir(&dir) {
                Ok(list) => list,
                Err(e) if dir == root => return Err(e).context("无法打开该文件夹"),
                Err(_) => {
                    search.stats.skipped += 1;
                    continue;
                }
            };
            let mut files = Vec::new();
            let mut dirs = Vec::new();
            for entry in list {
                if cancel.load(Ordering::Relaxed) {
                    return Ok(());
                }
                entries += 1;
                if entries > 500_000 {
                    search.stats.truncated = true;
                    break;
                }
                let Ok(entry) = entry else {
                    search.stats.skipped += 1;
                    continue;
                };
                let Ok(kind) = entry.file_type() else {
                    search.stats.skipped += 1;
                    continue;
                };
                let name = entry.file_name();
                let s = name.to_string_lossy();
                if kind.is_symlink() || excluded(&s, kind.is_dir()) || hidden(&entry) {
                    continue;
                }
                if kind.is_dir() {
                    if depth >= 48 {
                        search.stats.truncated = true;
                        continue;
                    }
                    dirs.push(entry.path());
                } else if kind.is_file()
                    && convert::TEXT_INPUTS.contains(&convert::ext(Path::new(&name)).as_str())
                {
                    if files.len() + search.stats.files >= MAX_FILES {
                        search.stats.truncated = true;
                        break;
                    }
                    files.push(entry);
                }
            }
            dirs.sort();
            stack.extend(dirs.into_iter().rev().map(|d| (d, depth + 1)));
            files.sort_by_key(|e| e.file_name());
            for entry in files {
                if search.stop() {
                    if search.stats.files >= MAX_FILES {
                        search.stats.truncated = true;
                    } else {
                        search.stats.capped = true;
                    }
                    break 'walk;
                }
                let path = entry.path();
                if let Some(doc) = open.remove(&key(&path)) {
                    search.visit(Document::open(doc, Some(&root)));
                    continue;
                }
                let Ok(meta) = entry.metadata() else {
                    search.stats.skipped += 1;
                    continue;
                };
                search.visit(Document {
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
    } else {
        for snapshot in snapshots {
            if search.stop() {
                search.stats.capped = true;
                break;
            }
            search.visit(Document::open(snapshot, None));
        }
    }
    if !cancel.load(Ordering::Relaxed) {
        if search.needle.is_none() {
            search.trim();
            search
                .batch
                .extend(search.ranked.drain(..).map(|(_, item)| item));
        }
        if !search.batch.is_empty() {
            search.flush();
        }
        (search.emit)(Update::Done(search.stats));
    }
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;

    fn collect(req: Request) -> Result<(Vec<Item>, Stats)> {
        let mut rows = vec![];
        let mut stats = Stats::default();
        run(req, &AtomicBool::new(false), |m| match m {
            Update::Rows(batch, _) => rows.extend(batch),
            Update::Done(s) => stats = s,
            Update::Error(e) => panic!("{e}"),
        })?;
        Ok((rows, stats))
    }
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
    #[test]
    fn folder_includes_unsaved_buffers_skips_hidden_and_decodes_mixed_files() -> Result<()> {
        let d = tempfile::tempdir()?;
        let root = d.path().join("笔记");
        let part = root.join("第二章");
        fs::create_dir_all(&part)?;
        for hidden in [".git", "node_modules", "target", "build", "rabbit-assets"] {
            fs::create_dir(root.join(hidden))?;
            fs::write(root.join(hidden).join("忽略.md"), "搜寻")?;
        }
        fs::write(root.join("资料.docx"), "搜寻")?;
        fs::write(root.join(".私有.md"), "搜寻")?;
        fs::write(root.join("note.md"), "磁盘副本")?;
        fs::write(
            part.join("末尾.md"),
            format!("\u{feff}{}\n搜寻", "a".repeat(3 * PAGE)),
        )?;
        let utf: Vec<u8> = "\u{feff}搜寻"
            .encode_utf16()
            .flat_map(u16::to_le_bytes)
            .collect();
        fs::write(part.join("表格.TXT"), utf)?;
        let (gb, _, _) = encoding_rs::GB18030.encode("甲 搜寻");
        fs::write(part.join("数据.markdown"), gb)?;
        let req = |s: &str, content| Request {
            root: Some(root.clone()),
            snapshots: vec![Snapshot {
                id: 8,
                revision: 13,
                title: "note.md".into(),
                path: Some(root.join("note.md")),
                buf: Buffer::new("改动 搜寻"),
                dirty: true,
            }],
            query: s.into(),
            content,
            case: false,
        };
        let (rows, stats) = collect(req("搜寻", true))?;
        assert_eq!(stats.files, 4);
        assert_eq!(rows.len(), 4, "{rows:#?}");
        assert!(rows[0].edited);
        assert!(matches!(
            &rows[0].location.source,
            Source::Open {
                id: 8,
                revision: 13
            }
        ));
        let row = rows.iter().find(|r| r.title == "末尾.md").unwrap();
        assert_eq!(row.location.found.as_ref().unwrap().0.start, PAGE * 3 + 1);
        assert_eq!(row.preview.as_ref().unwrap().line, 2);
        assert!(collect(req("磁盘副本", true))?.0.is_empty());
        assert_eq!(
            collect(req("第二章 数据", false))?.0[0].title,
            "数据.markdown"
        );
        let cancel = AtomicBool::new(true);
        run(req("搜寻", true), &cancel, |_| {
            panic!("取消后不能再发送结果")
        })?;
        Ok(())
    }
    #[test]
    fn workspace_reads_paged_gb_and_utf16_at_the_same_offsets_as_the_editor() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let root = dir.path().to_owned();
        let prefix = "小兔子 🐇\r\n".repeat(230001);
        let tail = "行末目标";
        let text = Buffer::new(format!("{prefix}{tail}"));
        use storage::Encoding::*;
        for enc in [Gb18030, Utf16Le, Utf16Be] {
            let file = root.join(format!("{enc:?}.md"));
            let stamp = storage::save(&file, &text, enc, None)?;
            assert!(stamp.len as usize >= storage::PAGED_FROM);
        }
        let (rows, stats) = collect(Request {
            root: Some(root),
            snapshots: vec![],
            query: tail.to_string(),
            content: true,
            case: true,
        })?;
        assert_eq!(stats.skipped, 0);
        assert_eq!(rows.len(), 3);
        for item in rows {
            assert_eq!(item.preview.unwrap().line, 230002);
            assert_eq!(item.location.found.unwrap().0, prefix.len()..text.len());
        }
        Ok(())
    }
    #[test]
    fn capped_matches_and_name_ranking() -> Result<()> {
        let mk = |title: &str| Snapshot {
            id: 1,
            revision: 1,
            title: title.into(),
            path: None,
            buf: Buffer::new("abc\n".repeat(PER_FILE * 5)),
            dirty: true,
        };
        let req = |query: &str, content| Request {
            root: None,
            snapshots: vec![mk("ABC-1.md"), mk("abc.md"), mk("zabc.md")],
            query: query.into(),
            content,
            case: true,
        };
        assert_eq!(collect(req("abc", false))?.0[0].title, "abc.md");
        assert_eq!(collect(req("ABC", true))?.0.len(), 0);
        let (rows, s) = collect(req("abc", true))?;
        assert_eq!(rows.len(), PER_FILE * 3);
        assert!(s.capped);
        Ok(())
    }
}
