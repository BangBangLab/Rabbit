//! Single-pass construction of a replacement snapshot. Copy only tiny gaps
//! between dense matches. Keep the untouched parts of large files shared.
use super::{Buffer, Link, Node, PAGE, Source};
use std::{io, ops::Range, sync::Arc};

const MEMORY: usize = 160 * 1024 * 1024;

pub(crate) struct Builder {
    original: Buffer,
    tail: Link,
    parts: Vec<Arc<Node>>,
    pending: Vec<u8>,
    consumed: usize,
    base: usize,
    allocated: usize,
}

impl Builder {
    pub fn new(original: &Buffer) -> Self {
        Self {
            original: original.clone(),
            tail: original.root.clone(),
            parts: vec![],
            pending: Vec::new(),
            consumed: 0,
            base: 0,
            allocated: 0,
        }
    }
    fn pending(&mut self) {
        if !self.pending.is_empty() {
            let len = self.pending.len();
            self.parts.push(
                Node::leaf(Source::memory(std::mem::take(&mut self.pending)), 0, len).unwrap(),
            );
        }
    }
    fn share_until(&mut self, end: usize) {
        self.pending();
        let (_, rest) = Node::split(self.tail.take(), self.consumed - self.base);
        let (gap, tail) = Node::split(rest, end - self.consumed);
        if let Some(node) = gap {
            self.parts.push(node);
        }
        self.base = end;
        self.tail = tail;
    }
    pub fn push(&mut self, r: &Range<usize>, text: &str) -> io::Result<()> {
        if r.start < self.consumed || r.end < r.start || r.end > self.original.len() {
            return Err(io::Error::other("替换的范围不再有效。"));
        }
        let gap = r.start - self.consumed;
        if gap > 0 && (gap > 96 || self.pending.is_empty() && self.consumed == 0) {
            self.share_until(r.start);
        } else if gap > 0 {
            self.original.visit(self.consumed..r.start, |b| {
                self.pending.extend_from_slice(b);
                Ok(())
            })?;
            self.allocated += gap;
        }
        self.allocated += text.len();
        if self.allocated > MEMORY || self.parts.len() > 750_000 {
            return Err(io::Error::other("替换产生的新内容过多，请缩小范围。"));
        }
        self.pending.extend_from_slice(text.as_bytes());
        if self.pending.len() >= PAGE {
            self.pending();
        }
        self.consumed = r.end;
        Ok(())
    }
    pub fn finish(mut self) -> io::Result<Buffer> {
        self.share_until(self.original.len());
        // Pair equally long slices recursively, preserving AVL balance even
        // when an untouched slice is itself a tall tree.
        fn build(parts: &[Arc<Node>]) -> Link {
            match parts {
                [] => None,
                [node] => Some(node.clone()),
                all => {
                    let (l, r) = all.split_at(all.len() / 2);
                    Node::join(build(l), build(r))
                }
            }
        }
        let result = Buffer {
            root: build(&self.parts),
            disk: self.original.disk,
        };
        if !result.writable() {
            return Err(io::Error::other("原文件读取异常，已取消替换。"));
        }
        // Memoize line counts away from the UI so the first status-bar
        // refresh after a sparse batch doesn't have to walk every leaf.
        if result.indexed() >= 1. {
            let _ = result.line_count();
        }
        Ok(result)
    }
}
