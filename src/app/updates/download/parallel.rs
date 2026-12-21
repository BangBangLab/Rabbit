//! Split only a slow, confirmed 206 response. The initial connection keeps
//! reading forwards. Up to three helpers take disjoint blocks from the tail.
//! File seeks and writes share a lock, network reads never do.
use super::{Installer, Open, Progress};
use anyhow::{Context, Result};
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom, Write},
    ops::Range,
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

const MIB: u64 = 1024 * 1024;
const HELPERS: usize = 3;

pub(super) fn worthwhile(bytes: u64, elapsed: Duration, remaining: u64) -> bool {
    // Do not split a connection just because TLS setup was slow. Start the
    // clock after the first read and ignore fast or nearly finished transfers.
    if elapsed < Duration::from_millis(1500) || remaining < 12 * MIB {
        return false;
    }
    let speed = bytes as f64 / elapsed.as_secs_f64();
    speed < (4 * MIB) as f64 && remaining as f64 > speed * 12.0
}

struct Batch<'a> {
    file: Mutex<&'a mut File>,
    remaining: Mutex<Range<u64>>,
    block: u64,
    stopped: AtomicBool,
    progress: &'a Progress,
}

impl Batch<'_> {
    fn claim(&self, front: bool) -> Option<Range<u64>> {
        let mut span = self.remaining.lock().unwrap();
        if span.is_empty() || self.stopped.load(Ordering::Acquire) {
            return None;
        }
        let n = self.block.min(span.end - span.start);
        if front {
            span.start += n;
            Some(span.start - n..span.start)
        } else {
            span.end -= n;
            Some(span.end..span.end + n)
        }
    }

    fn copy(&self, reader: &mut dyn Read, span: &mut Range<u64>) -> Result<()> {
        let mut data = [0; 64 * 1024];
        while !span.is_empty() && !self.stopped.load(Ordering::Acquire) {
            self.progress.active()?;
            let limit = (span.end - span.start).min(data.len() as u64) as usize;
            let n = match reader.read(&mut data[..limit]) {
                Ok(0) | Err(_) => break,
                Ok(n) => n,
            };
            self.progress.active()?;
            let mut file = self.file.lock().unwrap();
            file.seek(SeekFrom::Start(span.start))?;
            file.write_all(&data[..n])
                .context(tr!("无法写入更新文件，请检查可用空间。"))?;
            span.start += n as u64;
            self.progress
                .received
                .fetch_add(n as u64, Ordering::Release);
        }
        Ok(())
    }

    fn original(
        &self,
        first: Range<u64>,
        reader: &mut dyn Read,
        installer: &Installer,
        open: &Open<'_>,
    ) -> Result<bool> {
        for mut part in std::iter::once(first).chain(std::iter::from_fn(|| self.claim(true))) {
            self.copy(reader, &mut part)?;
            if !part.is_empty() {
                // The first connection broke. Complete its outstanding block
                // like any other helper, keeping all previously written parts.
                return self.tail(part, installer, open);
            }
        }
        Ok(true)
    }

    fn tail(&self, first: Range<u64>, installer: &Installer, open: &Open<'_>) -> Result<bool> {
        for mut part in std::iter::once(first).chain(std::iter::from_fn(|| self.claim(false))) {
            for _ in 0..3 {
                self.progress.active()?;
                if self.stopped.load(Ordering::Acquire) {
                    return Ok(false);
                }
                let Ok(mut response) = open(installer, part.clone()) else {
                    continue;
                };
                if response.range.as_ref() != Some(&part) {
                    // Never append a whole-file 200 to a partial download.
                    return Ok(false);
                }
                self.copy(&mut response.reader, &mut part)?;
                if part.is_empty() {
                    if !matches!(response.reader.read(&mut [0]), Ok(0)) {
                        return Ok(false);
                    }
                    break;
                }
            }
            if !part.is_empty() {
                return Ok(false);
            }
        }
        Ok(true)
    }

    fn report(&self, outcome: Result<bool>) -> Result<bool> {
        if !matches!(outcome, Ok(true)) {
            self.stopped.store(true, Ordering::Release);
        }
        outcome
    }
}

/// All workers are joined before the file can be verified, truncated or
/// dropped. False means the server stopped providing usable ranges.
pub(super) fn finish(
    file: &mut File,
    installer: &Installer,
    progress: &Progress,
    open: &Open<'_>,
    reader: &mut dyn Read,
    offset: u64,
) -> Result<bool> {
    let batch = Batch {
        file: Mutex::new(file),
        remaining: Mutex::new(offset..installer.size),
        block: ((installer.size - offset) / 12).clamp(2 * MIB, 8 * MIB),
        stopped: AtomicBool::new(false),
        progress,
    };
    std::thread::scope(|scope| {
        let Some(head) = batch.claim(true) else {
            return Ok(true);
        };
        let mut workers = Vec::with_capacity(HELPERS);
        let shared = &batch;
        for _ in 0..HELPERS {
            let Some(first) = shared.claim(false) else {
                break;
            };
            let Ok(worker) = std::thread::Builder::new()
                .name("rabbit-update-part".into())
                .spawn_scoped(
                    scope,
                    crate::app::i18n::worker(move || {
                        shared.report(shared.tail(first, installer, open))
                    }),
                )
            else {
                return shared.report(Ok(false));
            };
            workers.push(worker);
        }
        let mut complete = batch.report(batch.original(head, reader, installer, open))?;
        for worker in workers {
            complete &= worker.join().expect("update part worker")?;
        }
        progress.active()?;
        Ok(complete)
    })
}

#[cfg(test)]
mod tests;
