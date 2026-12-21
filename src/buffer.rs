//! Persistent piece tree. Positions are UTF-8 byte offsets into the source,
//! including the original line endings. The initial leaf of a large file costs
//! one handle, even for a multi-gigabyte document. There is no unsafe mmap.
mod batch;
mod checkpoint;
mod disk;
mod legacy;
mod lines;
mod source;
mod tree;
mod utf8;

pub(crate) use batch::Builder;
pub use lines::{Line, WRAP};
use source::Source;
use std::{
    fs::File,
    io::{self, Write},
    ops::Range,
    sync::Arc,
};
use tree::{Link, Node};
use utf8::Utf8Check;

pub const PAGE: usize = 64 * 1024;

/// A cheap immutable snapshot. Replacing text path-copies only affected nodes.
#[derive(Clone, Default)]
pub struct Buffer {
    root: Link,
    disk: Option<Arc<Source>>,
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
        self.disk.as_ref().is_some_and(|source| source.failed())
    }
    pub fn bad_encoding(&self) -> bool {
        self.disk
            .as_ref()
            .is_some_and(|source| source.bad_encoding())
    }
    pub fn writable(&self) -> bool {
        !self.bad_encoding() && !self.failed()
    }
    pub fn indexed(&self) -> f32 {
        self.disk.as_ref().map_or(1., |source| source.indexed())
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
        if !self.writable() || !check.complete() {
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
}
