//! Immutable AVL pieces. Only nodes along the edited paths are copied.
use super::Source;
use std::{
    io,
    ops::Range,
    sync::{Arc, OnceLock},
};

pub(super) type Link = Option<Arc<Node>>;

enum Content {
    Leaf(Arc<Source>, usize),
    Branch(Arc<Node>, Arc<Node>),
}

pub(super) struct Node {
    content: Content,
    pub(super) len: usize,
    height: u8,
    lines: OnceLock<usize>,
}

impl Node {
    pub(super) fn leaf(src: Arc<Source>, start: usize, len: usize) -> Link {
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
                && let (Some(x), Some(y)) = (x.memory_bytes(), y.memory_bytes())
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

    pub(super) fn join(a: Link, b: Link) -> Link {
        match (a, b) {
            (None, x) | (x, None) => x,
            (Some(a), Some(b)) => Some(Self::concat(a, b)),
        }
    }

    pub(super) fn split(root: Link, pos: usize) -> (Link, Link) {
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

    pub(super) fn visit(
        &self,
        r: Range<usize>,
        f: &mut dyn FnMut(&[u8]) -> io::Result<()>,
    ) -> io::Result<()> {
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

    pub(super) fn rank(&self, pos: usize) -> Option<usize> {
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

    pub(super) fn select(&self, n: usize) -> Option<usize> {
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

    pub(super) fn leaves(
        &self,
        f: &mut impl FnMut(&Arc<Source>, Range<usize>) -> io::Result<()>,
    ) -> io::Result<()> {
        match &self.content {
            Content::Leaf(src, start) => f(src, *start..*start + self.len),
            Content::Branch(a, b) => {
                a.leaves(f)?;
                b.leaves(f)
            }
        }
    }
}
