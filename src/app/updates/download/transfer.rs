//! Keep partial data only for the life of one download, from one source.
//! Retrying an interrupted response never changes the expected digest.
use super::{Installer, Open, Progress, parallel};
use anyhow::{Context, Result, bail, ensure};
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{Read, Seek, Write},
    sync::atomic::Ordering,
    time::Instant,
};

enum Outcome {
    Finished,
    Interrupted,
    Split,
}

#[derive(Default)]
struct Stream {
    count: u64,
    hash: Sha256,
}

impl Stream {
    /// A premature EOF or an interrupted socket is retryable. A local write
    /// failure or corrupt data must never be appended to by a new request.
    fn copy(
        &mut self,
        mut source: impl Read,
        mut destination: impl Write,
        installer: &Installer,
        progress: &Progress,
        adaptive: bool,
    ) -> Result<Outcome> {
        progress.total.store(installer.size, Ordering::Release);
        let mut data = [0; 64 * 1024];
        let mut sample = None;
        loop {
            progress.active()?;
            let n = match source.read(&mut data) {
                Ok(0) => break,
                Ok(n) => n,
                Err(_) => return Ok(Outcome::Interrupted),
            };
            self.count += n as u64;
            ensure!(
                self.count <= installer.size,
                tr!("安装包过大，已停止下载。")
            );
            destination
                .write_all(&data[..n])
                .context(tr!("无法写入更新文件，请检查可用空间。"))?;
            self.hash.update(&data[..n]);
            progress.received.fetch_max(self.count, Ordering::Release);
            if adaptive {
                let (start, first) = *sample.get_or_insert_with(|| (Instant::now(), self.count));
                if parallel::worthwhile(
                    self.count - first,
                    start.elapsed(),
                    installer.size - self.count,
                ) {
                    return Ok(Outcome::Split);
                }
            }
        }
        Ok(if self.count == installer.size {
            Outcome::Finished
        } else {
            Outcome::Interrupted
        })
    }

    fn check(self, installer: &Installer, progress: &Progress) -> Result<()> {
        ensure!(
            self.count == installer.size,
            tr!("安装包不完整，请重新下载。")
        );
        ensure!(
            <[u8; 32]>::from(self.hash.finalize()) == installer.digest,
            tr!("安装包未通过 SHA-256 校验，已停止安装。")
        );
        progress.active()
    }
}

pub(super) fn verify(file: impl Read, installer: &Installer, progress: &Progress) -> Result<()> {
    let mut stream = Stream::default();
    ensure!(
        matches!(
            stream.copy(file, std::io::sink(), installer, progress, false)?,
            Outcome::Finished
        ),
        tr!("安装包读取中断，请重试。")
    );
    stream.check(installer, progress)
}

pub(super) fn download(
    file: &mut File,
    installer: &Installer,
    progress: &Progress,
    get: &Open<'_>,
) -> Result<()> {
    let mut stream = Stream::default();
    let mut adaptive = true;
    for _ in 0..3 {
        progress.active()?;
        let requested = stream.count..installer.size;
        let mut response = get(installer, requested.clone())?;
        if response.range.is_none() && stream.count != 0 {
            file.rewind()?;
            file.set_len(0)?;
            stream = Stream::default();
            progress.received.store(0, Ordering::Release);
        }
        ensure!(
            response.range.as_ref().is_none_or(|r| r == &requested),
            tr!("续传位置不正确，请重试。")
        );
        match stream.copy(
            &mut response.reader,
            &mut *file,
            installer,
            progress,
            adaptive && response.range.is_some(),
        )? {
            Outcome::Finished => return stream.check(installer, progress),
            Outcome::Interrupted => {}
            Outcome::Split => {
                if parallel::finish(
                    file,
                    installer,
                    progress,
                    get,
                    &mut response.reader,
                    stream.count,
                )? {
                    // Parts arrived out of order. Hash the entire file in order
                    // before it can replace anything in the update cache.
                    file.rewind()?;
                    return verify(file, installer, progress);
                }
                // Keep only the already hashed prefix. Do not try parallel
                // mode again if a CDN stops honoring byte ranges.
                adaptive = false;
                file.set_len(stream.count)?;
                file.seek(std::io::SeekFrom::Start(stream.count))?;
                progress.received.store(stream.count, Ordering::Release);
            }
        }
        if stream.count == installer.size {
            break;
        }
    }
    bail!(tr!("下载中断，请重试。"))
}
