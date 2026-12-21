//! Shared file handle, page cache and read/encoding health.
use super::{PAGE, legacy, utf8::Utf8Check};
use lru::LruCache;
use memchr::memchr_iter;
use std::{
    fs::File,
    io::{self, Read, Seek, SeekFrom},
    num::NonZeroUsize,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
};

const CACHE_PAGES: usize = 64;

pub(super) struct Page {
    pub(super) data: Vec<u8>,
    breaks: OnceLock<Vec<u16>>,
}

impl Page {
    pub(super) fn rank(&self, end: usize) -> usize {
        self.breaks
            .get_or_init(|| memchr_iter(b'\n', &self.data).map(|i| i as u16).collect())
            .partition_point(|&i| (i as usize) < end)
    }
}

pub(super) struct Disk {
    file: Mutex<File>,
    skip: u64,
    pub(super) legacy: Option<legacy::Map>,
    cache: Mutex<LruCache<usize, Arc<Page>>>,
    bad_read: AtomicBool,
    bad_utf8: AtomicBool,
}

impl Disk {
    pub(super) fn new(file: File, skip: u64, legacy: Option<legacy::Map>) -> Self {
        Self {
            file: Mutex::new(file),
            skip,
            legacy,
            cache: Mutex::new(LruCache::new(NonZeroUsize::new(CACHE_PAGES).unwrap())),
            bad_read: AtomicBool::new(false),
            bad_utf8: AtomicBool::new(false),
        }
    }

    pub(super) fn failed(&self) -> bool {
        self.bad_read.load(Ordering::Relaxed)
    }

    pub(super) fn bad_encoding(&self) -> bool {
        self.bad_utf8.load(Ordering::Acquire)
    }

    pub(super) fn validate(&self, check: &mut Utf8Check, bytes: &[u8], end: bool) {
        if !self.bad_utf8.load(Ordering::Relaxed)
            && (!check.chunk(bytes) || end && !check.complete())
        {
            self.bad_utf8.store(true, Ordering::Release);
        }
    }

    pub(super) fn read(&self, offset: usize, dst: &mut [u8]) -> io::Result<()> {
        let mut file = self.file.lock().unwrap_or_else(|e| e.into_inner());
        let result = file
            .seek(SeekFrom::Start(self.skip + offset as u64))
            .and_then(|_| file.read_exact(dst));
        if result.is_err() {
            self.bad_read.store(true, Ordering::Relaxed);
        }
        result
    }

    pub(super) fn page(&self, i: usize, len: usize) -> io::Result<Arc<Page>> {
        if let Some(page) = self.cache.lock().unwrap().get(&i) {
            return Ok(page.clone());
        }
        let data = if let Some(map) = &self.legacy {
            map.page(self, i)
                .inspect_err(|_| self.bad_read.store(true, Ordering::Release))?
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
