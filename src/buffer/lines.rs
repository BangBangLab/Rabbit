//! Physical line numbers and bounded display rows for long lines.
use super::{Buffer, utf8::line_text};
use memchr::{memchr, memrchr};

/// Only split a physical line after at least this many bytes without LF.
/// Synthetic line breaks are display positions and are never written to disk.
pub const WRAP: usize = 4096;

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
