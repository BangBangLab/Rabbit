//! Memory and file sources share page offsets and a cumulative line index.
use super::{PAGE, disk::Disk, utf8::Utf8Check};
use memchr::memchr_iter;
use std::{
    fs::File,
    io,
    ops::Range,
    sync::{Arc, RwLock},
};

enum Backing {
    Memory(Vec<u8>),
    File(Disk),
}

pub(super) struct Source {
    data: Backing,
    len: usize,
    /// Number of line breaks before each page. Populated progressively.
    prefix: RwLock<Vec<usize>>,
}

impl Source {
    pub(super) fn memory(data: Vec<u8>) -> Arc<Self> {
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

    pub(super) fn from_disk(disk: Disk, len: usize, prefix: Vec<usize>) -> Arc<Self> {
        Arc::new(Self {
            data: Backing::File(disk),
            len,
            prefix: RwLock::new(prefix),
        })
    }

    pub(super) fn memory_bytes(&self) -> Option<&[u8]> {
        match &self.data {
            Backing::Memory(bytes) => Some(bytes),
            Backing::File(_) => None,
        }
    }

    pub(super) fn as_disk(&self) -> Option<&Disk> {
        match &self.data {
            Backing::Memory(_) => None,
            Backing::File(disk) => Some(disk),
        }
    }

    pub(super) fn failed(&self) -> bool {
        self.as_disk().is_some_and(Disk::failed)
    }

    pub(super) fn bad_encoding(&self) -> bool {
        self.as_disk().is_some_and(Disk::bad_encoding)
    }

    pub(super) fn indexed(&self) -> f32 {
        if self.as_disk().is_some_and(|d| d.legacy.is_some()) {
            return 1.;
        }
        let pages = self.prefix.read().unwrap().len() - 1;
        (pages as f64 / self.len.div_ceil(PAGE).max(1) as f64).min(1.) as f32
    }

    pub(super) fn disk(file: File, skip: u64, len: usize) -> io::Result<Arc<Self>> {
        let source = Self::from_disk(Disk::new(file, skip, None), len, vec![0]);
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
                    disk.validate(&mut check, &buf[..size], start + size == len);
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

    pub(super) fn visit(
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
    pub(super) fn rank(&self, pos: usize) -> Option<usize> {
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
    pub(super) fn select(&self, n: usize) -> Option<usize> {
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
