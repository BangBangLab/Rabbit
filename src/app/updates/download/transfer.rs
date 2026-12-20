//! Keep partial data only for the life of one download, from one source.
//! Retrying an interrupted response never changes the expected digest.
use super::{Installer, Progress, Transfer};
use anyhow::{Context, Result, bail, ensure};
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::{Read, Seek, Write},
    sync::atomic::Ordering,
};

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
    ) -> Result<bool> {
        progress.total.store(installer.size, Ordering::Release);
        let mut data = [0; 64 * 1024];
        loop {
            progress.active()?;
            let n = match source.read(&mut data) {
                Ok(0) => break,
                Ok(n) => n,
                Err(_) => return Ok(false),
            };
            self.count += n as u64;
            ensure!(self.count <= installer.size, "安装包过大，已停止下载。");
            destination
                .write_all(&data[..n])
                .context("无法写入更新文件，请检查可用空间。")?;
            self.hash.update(&data[..n]);
            progress.received.store(self.count, Ordering::Release);
        }
        Ok(self.count == installer.size)
    }

    fn check(self, installer: &Installer, progress: &Progress) -> Result<()> {
        ensure!(self.count == installer.size, "安装包不完整，请重新下载。");
        ensure!(
            <[u8; 32]>::from(self.hash.finalize()) == installer.digest,
            "安装包未通过 SHA-256 校验，已停止安装。"
        );
        progress.active()
    }
}

pub(super) fn verify(file: File, installer: &Installer, progress: &Progress) -> Result<()> {
    let mut stream = Stream::default();
    ensure!(
        stream.copy(file, std::io::sink(), installer, progress)?,
        "安装包读取中断，请重试。"
    );
    stream.check(installer, progress)
}

pub(super) fn download(
    file: &mut File,
    installer: &Installer,
    progress: &Progress,
    mut get: impl FnMut(&Installer, u64) -> Result<Transfer>,
) -> Result<()> {
    let mut stream = Stream::default();
    for _ in 0..3 {
        progress.active()?;
        let response = get(installer, stream.count)?;
        if response.start == 0 && stream.count != 0 {
            file.rewind()?;
            file.set_len(0)?;
            stream = Stream::default();
            progress.received.store(0, Ordering::Release);
        }
        ensure!(response.start == stream.count, "续传位置不正确，请重试。");
        if stream.copy(response.reader, &mut *file, installer, progress)? {
            return stream.check(installer, progress);
        }
        if stream.count == installer.size {
            break;
        }
    }
    bail!("下载中断，请重试。")
}
