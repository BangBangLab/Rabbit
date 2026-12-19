//! Persistent piece tree. Positions are UTF-8 byte offsets into the source,
//! including the original line endings. The initial leaf of a large file costs
//! one handle, even for a multi-gigabyte document. There is no unsafe mmap.
use lru::LruCache;
use memchr::{memchr, memchr_iter, memrchr};
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::num::NonZeroUsize;
use std::ops::Range;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
mod batch;
mod checkpoint;
mod legacy;
pub(crate) use batch::Builder;

/// A paged source can split a UTF-8 scalar between any two reads. Validate
/// progressively and leave the last incomplete character for the next chunk.
#[derive(Default)]
struct Utf8Check {
    tail: [u8; 4],
    used: usize,
}
impl Utf8Check {
    fn chunk(&mut self, mut bytes: &[u8]) -> bool {
        if memchr(0, bytes).is_some() {
            return false;
        }
        if self.used > 0 {
            let required = match self.tail[0] {
                0xc2..=0xdf => 2,
                0xe0..=0xef => 3,
                0xf0..=0xf4 => 4,
                _ => return false,
            };
            let take = (required - self.used).min(bytes.len());
            self.tail[self.used..self.used + take].copy_from_slice(&bytes[..take]);
            self.used += take;
            if self.used < required {
                return true;
            }
            if std::str::from_utf8(&self.tail[..required]).is_err() {
                return false;
            }
            self.used = 0;
            bytes = &bytes[take..];
        }
        if let Err(err) = simdutf8::compat::from_utf8(bytes) {
            if err.error_len().is_some() {
                return false;
            }
            let rest = &bytes[err.valid_up_to()..];
            self.tail[..rest.len()].copy_from_slice(rest);
            self.used = rest.len();
        }
        true
    }
}

fn line_text(bytes: Vec<u8>) -> String {
    String::from_utf8(bytes).unwrap_or_else(|e| {
        // Preserve byte coordinates even before the background scan has
        // reported a damaged input. The original bytes stay untouched.
        let mut s = String::with_capacity(e.as_bytes().len());
        for chunk in e.as_bytes().utf8_chunks() {
            s.push_str(chunk.valid());
            s.extend(std::iter::repeat_n('?', chunk.invalid().len()));
        }
        s
    })
}

pub const PAGE: usize = 64 * 1024;
const CACHE_PAGES: usize = 64;
/// Only split a physical line after at least this many bytes without LF.
/// Synthetic line breaks are display positions and are never written to disk.
pub const WRAP: usize = 4096;

struct Page {
    data: Vec<u8>,
    breaks: OnceLock<Vec<u16>>,
}

impl Page {
    fn rank(&self, end: usize) -> usize {
        self.breaks
            .get_or_init(|| memchr_iter(b'\n', &self.data).map(|i| i as u16).collect())
            .partition_point(|&i| (i as usize) < end)
    }
}

struct Disk {
    file: Mutex<File>,
    skip: u64,
    legacy: Option<legacy::Map>,
    cache: Mutex<LruCache<usize, Arc<Page>>>,
    bad_read: AtomicBool,
    bad_utf8: AtomicBool,
}

impl Disk {
    fn read(&self, offset: usize, dst: &mut [u8]) -> io::Result<()> {
        let mut file = self.file.lock().unwrap_or_else(|e| e.into_inner());
        let result = file
            .seek(SeekFrom::Start(self.skip + offset as u64))
            .and_then(|_| file.read_exact(dst));
        if result.is_err() {
            self.bad_read.store(true, Ordering::Relaxed);
        }
        result
    }

    fn page(&self, i: usize, len: usize) -> io::Result<Arc<Page>> {
        if let Some(page) = self.cache.lock().unwrap().get(&i) {
            return Ok(page.clone());
        }
        let data = if let Some(map) = &self.legacy {
            map.page(self, i)?
        } else {
            let mut data = vec![0; PAGE.min(len - i * PAGE)];
            self.read(i * PAGE, &mut data)?;
            data
        };
        let page = Arc::new(Page {
            data,
            breaks: OnceLock::new(),
        });
        self.cache.lock().unwrap().put(i, page.clone());
        Ok(page)
    }
}

enum Backing {
    Memory(Vec<u8>),
    File(Disk),
}

struct Source {
    data: Backing,
    len: usize,
    /// Number of line breaks before each page. Populated progressively.
    prefix: RwLock<Vec<usize>>,
}

impl Source {
    fn memory(data: Vec<u8>) -> Arc<Self> {
        let mut prefix = vec![0];
        for page in data.chunks(PAGE) {
            prefix.push(prefix.last().unwrap() + memchr_iter(b'\n', page).count());
        }
        Arc::new(Self {
            len: data.len(),
            data: Backing::Memory(data),
            prefix: RwLock::new(prefix),
        })
    }

    fn disk(file: File, skip: u64, len: usize) -> io::Result<Arc<Self>> {
        let source = Arc::new(Self {
            data: Backing::File(Disk {
                file: Mutex::new(file),
                skip,
                legacy: None,
                cache: Mutex::new(LruCache::new(NonZeroUsize::new(CACHE_PAGES).unwrap())),
                bad_read: AtomicBool::new(false),
                bad_utf8: AtomicBool::new(false),
            }),
            len,
            prefix: RwLock::new(vec![0]),
        });
        // A weak reference cancels indexing when the last tab/snapshot closes.
        let weak = Arc::downgrade(&source);
        std::thread::Builder::new()
            .name("line-index".into())
            .spawn(move || {
                let mut buf = vec![0; PAGE * 8];
                let mut count = 0;
                let mut check = Utf8Check::default();
                for start in (0..len).step_by(buf.len()) {
                    let Some(src) = weak.upgrade() else { break };
                    let Backing::File(disk) = &src.data else {
                        return;
                    };
                    let size = buf.len().min(len - start);
                    if disk.read(start, &mut buf[..size]).is_err() {
                        break;
                    }
                    if !disk.bad_utf8.load(Ordering::Relaxed)
                        && (!check.chunk(&buf[..size]) || start + size == len && check.used > 0)
                    {
                        disk.bad_utf8.store(true, Ordering::Release);
                    }
                    let mut counts = [0; 8];
                    let mut n = 0;
                    for page in buf[..size].chunks(PAGE) {
                        count += memchr_iter(b'\n', page).count();
                        counts[n] = count;
                        n += 1;
                    }
                    src.prefix.write().unwrap().extend_from_slice(&counts[..n]);
                    // Yield without holding the last reader of a closed tab.
                    drop(src);
                    std::thread::yield_now();
                }
            })?;
        Ok(source)
    }

    fn visit(
        &self,
        range: Range<usize>,
        f: &mut dyn FnMut(&[u8]) -> io::Result<()>,
    ) -> io::Result<()> {
        if range.is_empty() {
            return Ok(());
        }
        match &self.data {
            Backing::Memory(bytes) => {
                for chunk in bytes[range].chunks(PAGE) {
                    f(chunk)?;
                }
            }
            Backing::File(disk) => {
                let mut p = range.start;
                let mut i = self.page_number(p);
                while p < range.end {
                    let page = disk.page(i, self.len)?;
                    let within = p - self.page_start(i);
                    let n = (page.data.len() - within).min(range.end - p);
                    f(&page.data[within..within + n])?;
                    p += n;
                    i += 1;
                }
            }
        }
        Ok(())
    }

    fn page_number(&self, pos: usize) -> usize {
        if let Backing::File(disk) = &self.data
            && let Some(map) = &disk.legacy
        {
            return map.locate(pos);
        }
        pos / PAGE
    }
    fn page_start(&self, page: usize) -> usize {
        if let Backing::File(disk) = &self.data
            && let Some(map) = &disk.legacy
        {
            return map.start(page);
        }
        page * PAGE
    }
    fn rank(&self, pos: usize) -> Option<usize> {
        let i = self.page_number(pos);
        let prefix = self.prefix.read().unwrap();
        if pos == self.len && prefix.len() > self.len.div_ceil(PAGE) {
            return prefix.last().copied();
        }
        let before = *prefix.get(i)?;
        drop(prefix);
        let rest = pos - self.page_start(i);
        if rest == 0 {
            return Some(before);
        }
        Some(
            before
                + match &self.data {
                    Backing::Memory(data) => memchr_iter(b'\n', &data[i * PAGE..pos]).count(),
                    Backing::File(disk) => disk.page(i, self.len).ok()?.rank(rest),
                },
        )
    }

    /// Index immediately after the nth LF in this source (n starts at one).
    fn select(&self, n: usize) -> Option<usize> {
        if n == 0 {
            return Some(0);
        }
        let prefix = self.prefix.read().unwrap();
        let i = prefix.partition_point(|&v| v < n).checked_sub(1)?;
        let index = n - prefix[i] - 1;
        drop(prefix);
        let start = self.page_start(i);
        if start >= self.len {
            return None;
        }
        let mut found = None;
        self.visit(start..self.len.min(self.page_start(i + 1)), &mut |bytes| {
            found = memchr_iter(b'\n', bytes).nth(index).map(|k| start + k + 1);
            Ok(())
        })
        .ok()?;
        found
    }
}

type Link = Option<Arc<Node>>;

enum Content {
    Leaf(Arc<Source>, usize),
    Branch(Arc<Node>, Arc<Node>),
}

struct Node {
    content: Content,
    len: usize,
    height: u8,
    lines: OnceLock<usize>,
}

impl Node {
    fn leaf(src: Arc<Source>, start: usize, len: usize) -> Link {
        (len > 0).then(|| {
            Arc::new(Self {
                content: Content::Leaf(src, start),
                len,
                height: 1,
                lines: OnceLock::new(),
            })
        })
    }

    fn branch(a: Arc<Node>, b: Arc<Node>) -> Arc<Node> {
        Arc::new(Self {
            len: a.len + b.len,
            height: a.height.max(b.height) + 1,
            content: Content::Branch(a, b),
            lines: OnceLock::new(),
        })
    }

    fn children(&self) -> (&Arc<Node>, &Arc<Node>) {
        match &self.content {
            Content::Branch(a, b) => (a, b),
            _ => unreachable!("an unbalanced side of an AVL tree must be a branch"),
        }
    }

    fn balance(a: Arc<Node>, b: Arc<Node>) -> Arc<Node> {
        if a.height > b.height + 1 {
            let (l, r) = a.children();
            if l.height >= r.height {
                Self::branch(l.clone(), Self::branch(r.clone(), b))
            } else {
                let (x, y) = r.children();
                Self::branch(
                    Self::branch(l.clone(), x.clone()),
                    Self::branch(y.clone(), b),
                )
            }
        } else if b.height > a.height + 1 {
            let (l, r) = b.children();
            if r.height >= l.height {
                Self::branch(Self::branch(a, l.clone()), r.clone())
            } else {
                let (x, y) = l.children();
                Self::branch(
                    Self::branch(a, x.clone()),
                    Self::branch(y.clone(), r.clone()),
                )
            }
        } else {
            Self::branch(a, b)
        }
    }

    fn concat(a: Arc<Node>, b: Arc<Node>) -> Arc<Node> {
        if a.height > b.height + 1 {
            let (l, r) = a.children();
            Self::balance(l.clone(), Self::concat(r.clone(), b))
        } else if b.height > a.height + 1 {
            let (l, r) = b.children();
            Self::balance(Self::concat(a, l.clone()), r.clone())
        } else if let (Content::Leaf(x, i), Content::Leaf(y, j)) = (&a.content, &b.content) {
            if Arc::ptr_eq(x, y) && *i + a.len == *j {
                return Self::leaf(x.clone(), *i, a.len + b.len).unwrap();
            }
            // Keep long runs of typing in compact pieces. Never copy file pages.
            if a.len + b.len <= 1024
                && let (Backing::Memory(x), Backing::Memory(y)) = (&x.data, &y.data)
            {
                let mut data = Vec::with_capacity(a.len + b.len);
                data.extend_from_slice(&x[*i..*i + a.len]);
                data.extend_from_slice(&y[*j..*j + b.len]);
                return Self::leaf(Source::memory(data), 0, a.len + b.len).unwrap();
            }
            Self::branch(a, b)
        } else {
            Self::branch(a, b)
        }
    }

    fn join(a: Link, b: Link) -> Link {
        match (a, b) {
            (None, x) | (x, None) => x,
            (Some(a), Some(b)) => Some(Self::concat(a, b)),
        }
    }

    fn split(root: Link, pos: usize) -> (Link, Link) {
        let Some(root) = root else {
            return (None, None);
        };
        if pos == 0 {
            return (None, Some(root));
        }
        if pos >= root.len {
            return (Some(root), None);
        }
        match &root.content {
            Content::Leaf(src, offset) => (
                Self::leaf(src.clone(), *offset, pos),
                Self::leaf(src.clone(), *offset + pos, root.len - pos),
            ),
            Content::Branch(a, b) if pos < a.len => {
                let (l, r) = Self::split(Some(a.clone()), pos);
                (l, Self::join(r, Some(b.clone())))
            }
            Content::Branch(a, b) => {
                let (l, r) = Self::split(Some(b.clone()), pos - a.len);
                (Self::join(Some(a.clone()), l), r)
            }
        }
    }

    fn visit(&self, r: Range<usize>, f: &mut dyn FnMut(&[u8]) -> io::Result<()>) -> io::Result<()> {
        if r.is_empty() {
            return Ok(());
        }
        match &self.content {
            Content::Leaf(src, start) => src.visit(*start + r.start..*start + r.end, f),
            Content::Branch(a, b) => {
                if r.start < a.len {
                    a.visit(r.start..r.end.min(a.len), f)?;
                }
                if r.end > a.len {
                    b.visit(r.start.saturating_sub(a.len)..r.end - a.len, f)?;
                }
                Ok(())
            }
        }
    }

    fn rank(&self, pos: usize) -> Option<usize> {
        if pos == 0 {
            return Some(0);
        }
        if pos == self.len
            && let Some(n) = self.lines.get()
        {
            return Some(*n);
        }
        let n = match &self.content {
            Content::Leaf(src, offset) => src.rank(*offset + pos)? - src.rank(*offset)?,
            Content::Branch(a, _) if pos <= a.len => a.rank(pos)?,
            Content::Branch(a, b) => a.rank(a.len)? + b.rank(pos - a.len)?,
        };
        if pos == self.len {
            let _ = self.lines.set(n);
        }
        Some(n)
    }

    fn select(&self, n: usize) -> Option<usize> {
        match &self.content {
            Content::Leaf(src, offset) => src
                .select(n + src.rank(*offset)?)?
                .checked_sub(*offset)
                .filter(|&i| i <= self.len),
            Content::Branch(a, b) => {
                let left = a.rank(a.len)?;
                if n <= left {
                    a.select(n)
                } else {
                    Some(a.len + b.select(n - left)?)
                }
            }
        }
    }
}

/// A cheap immutable snapshot. Replacing text path-copies only affected nodes.
#[derive(Clone, Default)]
pub struct Buffer {
    root: Link,
    disk: Option<Arc<Source>>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub start: usize,
    pub end: usize,
    pub next: usize,
    pub text: String,
    pub soft: bool,
}

impl Line {
    pub fn contains(&self, pos: usize) -> bool {
        pos >= self.start
            && (pos < self.next || (!self.soft && self.next == self.end && pos == self.end))
    }
    pub fn is_last(&self) -> bool {
        !self.soft && self.end == self.next
    }
}

impl Buffer {
    pub fn new(text: impl Into<String>) -> Self {
        let data = text.into().into_bytes();
        let len = data.len();
        Self {
            root: Node::leaf(Source::memory(data), 0, len),
            disk: None,
        }
    }

    pub fn from_file(file: File, skip: u64, len: usize) -> io::Result<Self> {
        let src = Source::disk(file, skip, len)?;
        Ok(Self {
            root: Node::leaf(src.clone(), 0, len),
            disk: Some(src),
        })
    }

    pub fn len(&self) -> usize {
        self.root.as_ref().map_or(0, |x| x.len)
    }
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
    /// Share a span of this immutable snapshot without copying its bytes.
    /// Positions are rounded down to a valid caret boundary.
    pub fn slice(&self, range: Range<usize>) -> Self {
        let start = self.floor(range.start);
        let end = self.floor(range.end);
        let (_, tail) = Node::split(self.root.clone(), start);
        let (root, _) = Node::split(tail, end.saturating_sub(start));
        Self {
            root,
            disk: self.disk.clone(),
        }
    }
    pub fn same(&self, other: &Self) -> bool {
        match (&self.root, &other.root) {
            (None, None) => true,
            (Some(a), Some(b)) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }
    /// Append an already validated suffix from the backing document.
    /// The prefix may contain edits. Share the suffix across history states.
    pub(crate) fn with_tail(&self, tail: &Self) -> Self {
        Self {
            root: Node::join(self.root.clone(), tail.root.clone()),
            disk: tail.disk.clone(),
        }
    }
    /// Join ranges from the same snapshot using the persistent tree. Even
    /// moving a chapter larger than RAM only copies boundary nodes.
    pub(crate) fn reorder(&self, spans: &[Range<usize>]) -> Self {
        let mut root = None;
        for span in spans.iter().filter(|s| !s.is_empty()) {
            root = Node::join(root, self.slice(span.clone()).root);
        }
        Self {
            root,
            disk: self.disk.clone(),
        }
    }
    pub fn failed(&self) -> bool {
        matches!(self.disk.as_deref().map(|s| &s.data), Some(Backing::File(disk)) if disk.bad_read.load(Ordering::Relaxed))
    }
    pub fn bad_encoding(&self) -> bool {
        matches!(self.disk.as_deref().map(|s| &s.data), Some(Backing::File(disk)) if disk.bad_utf8.load(Ordering::Acquire))
    }
    pub fn writable(&self) -> bool {
        !self.bad_encoding() && !self.failed()
    }
    pub fn indexed(&self) -> f32 {
        match &self.disk {
            Some(src) if matches!(&src.data, Backing::File(disk) if disk.legacy.is_some()) => 1.,
            Some(src) => ((src.prefix.read().unwrap().len() - 1) as f64
                / src.len.div_ceil(PAGE).max(1) as f64)
                .min(1.) as f32,
            _ => 1.,
        }
    }
    pub fn line_count(&self) -> Option<usize> {
        self.line_number(self.len())
    }
    pub fn line_number(&self, pos: usize) -> Option<usize> {
        self.root
            .as_ref()
            .map_or(Some(1), |node| node.rank(pos.min(node.len)).map(|n| n + 1))
    }
    pub fn goto_line(&self, n: usize) -> Option<usize> {
        if n <= 1 {
            Some(0)
        } else {
            self.root.as_ref()?.select(n - 1)
        }
    }

    pub fn visit(
        &self,
        range: Range<usize>,
        mut f: impl FnMut(&[u8]) -> io::Result<()>,
    ) -> io::Result<()> {
        if let Some(root) = &self.root {
            root.visit(range.start..range.end.min(root.len), &mut f)?;
        }
        Ok(())
    }
    pub fn write_to(&self, mut w: impl Write) -> io::Result<()> {
        let verify = self.indexed() < 1.;
        let mut check = Utf8Check::default();
        let invalid =
            || io::Error::new(io::ErrorKind::InvalidData, "内容包含无效 UTF-8，已停止保存");
        self.visit(0..self.len(), |bytes| {
            if verify && !check.chunk(bytes) {
                return Err(invalid());
            }
            w.write_all(bytes)
        })?;
        if !self.writable() || check.used > 0 {
            return Err(invalid());
        }
        Ok(())
    }
    pub fn try_bytes(&self, r: Range<usize>) -> io::Result<Vec<u8>> {
        let mut data = Vec::with_capacity(r.end.min(self.len()).saturating_sub(r.start));
        self.visit(r, |b| {
            data.extend_from_slice(b);
            Ok(())
        })?;
        Ok(data)
    }
    pub fn bytes(&self, r: Range<usize>) -> Vec<u8> {
        let count = r.end.min(self.len()).saturating_sub(r.start);
        self.try_bytes(r).unwrap_or_else(|_| vec![b'?'; count])
    }
    pub fn byte(&self, pos: usize) -> Option<u8> {
        if pos >= self.len() {
            return None;
        }
        let mut result = None;
        self.visit(pos..pos + 1, |b| {
            result = b.first().copied();
            Ok(())
        })
        .ok()?;
        result
    }
    pub fn text(&self, r: Range<usize>) -> String {
        String::from_utf8(self.bytes(r))
            .unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned())
    }
    pub fn full_text(&self) -> io::Result<String> {
        String::from_utf8(self.try_bytes(0..self.len())?)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
    }
    pub fn splice(&mut self, r: Range<usize>, text: &str) {
        let (left, tail) = Node::split(self.root.take(), r.start);
        let (_, right) = Node::split(tail, r.end.saturating_sub(r.start));
        let insert = if text.is_empty() {
            None
        } else {
            Self::new(text).root
        };
        self.root = Node::join(Node::join(left, insert), right);
    }

    pub fn floor(&self, pos: usize) -> usize {
        let mut p = pos.min(self.len());
        for _ in 0..3 {
            if p == 0 || !self.byte(p).is_some_and(|b| b & 0xc0 == 0x80) {
                break;
            }
            p -= 1;
        }
        if p > 0 && self.byte(p) == Some(b'\n') && self.byte(p - 1) == Some(b'\r') {
            p -= 1;
        }
        p
    }

    // A long-line cut at k * WRAP is rounded forward to a character boundary.
    fn cut(&self, mut pos: usize) -> usize {
        for _ in 0..3 {
            if !self.byte(pos).is_some_and(|b| b & 0xc0 == 0x80) {
                break;
            }
            pos += 1;
        }
        if self.byte(pos) == Some(b'\n') {
            pos += 1;
        }
        pos.min(self.len())
    }

    pub fn line_start(&self, pos: usize) -> usize {
        let pos = pos.min(self.len());
        if pos == 0 {
            return 0;
        }
        let base = pos.saturating_sub(2 * WRAP + 8);
        let data = self.bytes(base..pos);
        let physical = memrchr(b'\n', &data).map_or(base, |i| base + i + 1);
        let mut grid = (pos / WRAP) * WRAP;
        if grid > 0 && (self.cut(grid) > pos || self.cut(grid) == self.len()) {
            grid -= WRAP;
        }
        if grid >= physical + WRAP {
            self.cut(grid)
        } else {
            physical
        }
    }

    pub fn line_at(&self, pos: usize) -> Line {
        self.line_from(self.line_start(pos))
    }

    pub fn line_from(&self, start: usize) -> Line {
        let start = start.min(self.len());
        let grid = if start >= WRAP
            && start % WRAP <= 3
            && self.cut(start / WRAP * WRAP) == start
            && self.byte(start - 1) != Some(b'\n')
        {
            (start / WRAP + 1) * WRAP
        } else {
            start.div_ceil(WRAP) * WRAP + WRAP
        };
        let limit = self.cut(grid.min(self.len()));
        let mut bytes = Vec::new();
        let mut p = start;
        let mut step = 160;
        while p < limit {
            let to = (p + step).min(limit);
            let old = bytes.len();
            if self
                .visit(p..to, |b| {
                    bytes.extend_from_slice(b);
                    Ok(())
                })
                .is_err()
            {
                bytes.resize(old + to - p, b'?');
            }
            if let Some(i) = memchr(b'\n', &bytes[old..]) {
                let next = p + i + 1;
                bytes.truncate(old + i);
                if bytes.last() == Some(&b'\r') {
                    bytes.pop();
                }
                return Line {
                    start,
                    end: start + bytes.len(),
                    next,
                    text: line_text(bytes),
                    soft: false,
                };
            }
            p = to;
            step *= 2;
        }
        Line {
            start,
            end: limit,
            next: limit,
            text: line_text(bytes),
            soft: limit < self.len(),
        }
    }

    pub fn previous_line(&self, start: usize) -> Option<Line> {
        (start > 0).then(|| self.line_at(start - 1))
    }
}
