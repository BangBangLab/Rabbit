//! The recovery file can reference ranges in an unchanged on-disk base.
//! This also handles saves that atomically replaced the original file:
//! offsets are defined relative to the last saved piece tree, not the file
//! handle the editor happened to start with.
use super::*;
use std::collections::BTreeMap;

impl Node {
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

fn put(w: &mut dyn Write, v: usize) -> io::Result<()> {
    w.write_all(&(v as u64).to_le_bytes())
}
fn get(r: &mut dyn Read) -> io::Result<usize> {
    let mut bytes = [0; 8];
    r.read_exact(&mut bytes)?;
    usize::try_from(u64::from_le_bytes(bytes)).map_err(|_| invalid())
}
fn invalid() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "恢复文件不完整，已保留原文件。")
}

impl Buffer {
    pub fn checkpoint(&self, base: Option<&Self>, w: &mut dyn Write) -> io::Result<()> {
        if !self.writable() {
            return Err(invalid());
        }
        let mut index = BTreeMap::new();
        if let Some(root) = base.and_then(|b| b.root.as_ref()) {
            let mut at = 0;
            root.leaves(&mut |source, r| {
                index.insert((Arc::as_ptr(source) as usize, r.start), (r.end, at));
                at += r.len();
                Ok(())
            })?;
        }
        put(w, self.len())?;
        if let Some(root) = &self.root {
            root.leaves(&mut |source, r| {
                let id = Arc::as_ptr(source) as usize;
                let mut pos = r.start;
                while pos < r.end {
                    if let Some((&(key, start), &(end, at))) = index.range(..=(id, pos)).next_back()
                        && key == id
                        && end > pos
                    {
                        let until = end.min(r.end);
                        w.write_all(&[1])?;
                        put(w, at + (pos - start))?;
                        put(w, until - pos)?;
                        pos = until;
                    } else {
                        let end = index
                            .range((id, pos + 1)..(id, r.end))
                            .next()
                            .map_or(r.end, |(&(.., start), _)| start);
                        w.write_all(&[2])?;
                        put(w, end - pos)?;
                        source.visit(pos..end, &mut |chunk| w.write_all(chunk))?;
                        pos = end;
                    }
                }
                Ok(())
            })?;
        }
        w.write_all(&[0])
    }

    pub fn restore_checkpoint(base: Option<&Self>, r: &mut dyn Read) -> io::Result<Self> {
        let expected = get(r)?;
        let max_inserted = 512 * 1024 * 1024;
        if expected > base.map_or(0, Self::len).saturating_add(max_inserted) {
            return Err(invalid());
        }
        let mut result = Self {
            root: None,
            disk: base.and_then(|b| b.disk.clone()),
        };
        let mut bytes = 0;
        for _ in 0..2_000_000 {
            let mut kind = [0; 1];
            r.read_exact(&mut kind)?;
            let piece = match kind[0] {
                0 if result.len() == expected => return Ok(result),
                1 => {
                    let b = base.ok_or_else(invalid)?;
                    let offset = get(r)?;
                    let n = get(r)?;
                    if n == 0
                        || n > expected - result.len()
                        || n > b.len().saturating_sub(offset)
                        || b.floor(offset) != offset
                        || b.floor(offset + n) != offset + n
                    {
                        return Err(invalid());
                    }
                    let (_, tail) = Node::split(b.root.clone(), offset);
                    let (part, _) = Node::split(tail, n);
                    part
                }
                2 => {
                    let n = get(r)?;
                    if n == 0 || n > expected - result.len() || n > max_inserted - bytes {
                        return Err(invalid());
                    }
                    bytes += n;
                    let mut data = Vec::with_capacity(n.min(PAGE));
                    r.take(n as u64).read_to_end(&mut data)?;
                    if data.len() != n || simdutf8::basic::from_utf8(&data).is_err() {
                        return Err(invalid());
                    }
                    Node::leaf(Source::memory(data), 0, n)
                }
                _ => return Err(invalid()),
            };
            result.root = Node::join(result.root.take(), piece);
        }
        Err(invalid())
    }
}
