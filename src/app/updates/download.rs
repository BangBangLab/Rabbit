//! Stage only an explicitly requested update. Use a private app cache,
//! verify every byte before publication and recheck at installer handoff.
use super::github::{self, Installer};
use anyhow::{Context, Result, ensure};
use semver::Version;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, AtomicU64, Ordering},
};
use tempfile::NamedTempFile;

#[derive(Default)]
pub(super) struct Progress {
    pub received: AtomicU64,
    pub total: AtomicU64,
    pub cancel: AtomicBool,
}
impl Progress {
    pub fn active(&self) -> Result<()> {
        ensure!(!self.cancel.load(Ordering::Acquire), "下载已取消。");
        Ok(())
    }
}

fn cache_dir() -> PathBuf {
    #[cfg(windows)]
    let root = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
    #[cfg(target_os = "macos")]
    let root = std::env::home_dir().map(|home| home.join("Library/Caches"));
    #[cfg(not(any(windows, target_os = "macos")))]
    let root = std::env::var_os("XDG_CACHE_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::home_dir().map(|home| home.join(".cache")));
    root.map(|dir| dir.join("RabbitMarkdown"))
        .unwrap_or_else(rabbit_markdown::storage::config_dir)
        .join("updates")
}

#[derive(Clone)]
pub(super) struct Ready {
    pub path: PathBuf,
    installer: Installer,
}

fn verify_stream(
    mut source: impl Read,
    mut destination: impl Write,
    installer: &Installer,
    progress: &Progress,
) -> Result<()> {
    progress.total.store(installer.size, Ordering::Release);
    let mut hash = Sha256::new();
    let mut data = [0; 64 * 1024];
    let mut count = 0u64;
    loop {
        progress.active()?;
        let n = source.read(&mut data).context("安装包读取中断，请重试。")?;
        if n == 0 {
            break;
        }
        count += n as u64;
        ensure!(count <= installer.size, "安装包过大，已停止下载。");
        destination
            .write_all(&data[..n])
            .context("无法写入更新文件，请检查可用空间。")?;
        hash.update(&data[..n]);
        progress.received.store(count, Ordering::Release);
    }
    ensure!(count == installer.size, "安装包不完整，请重新下载。");
    ensure!(
        <[u8; 32]>::from(hash.finalize()) == installer.digest,
        "安装包未通过 SHA-256 校验，已停止安装。"
    );
    progress.active()
}

impl Ready {
    pub fn verify(&self, progress: &Progress) -> Result<()> {
        let meta = self
            .path
            .symlink_metadata()
            .context("找不到安装包，请重新下载。")?;
        ensure!(
            meta.is_file() && meta.len() == self.installer.size,
            "本地安装包已变化，请重新下载。"
        );
        let file = File::open(&self.path).context("无法读取本地安装包。")?;
        verify_stream(file, std::io::sink(), &self.installer, progress)
    }
}

fn stage(
    root: &Path,
    installer: Installer,
    progress: &Progress,
    get: impl FnOnce(&Installer) -> Result<Box<dyn Read>>,
) -> Result<Ready> {
    progress.active()?;
    fs::create_dir_all(root).context("无法创建 Rabbit 更新目录。")?;
    let ready = Ready {
        path: root.join(&installer.name),
        installer,
    };
    if ready.path.try_exists()? {
        ensure!(
            ready.path.symlink_metadata()?.is_file(),
            "更新目录内的目标不是普通文件。"
        );
        if ready.verify(progress).is_ok() {
            return Ok(ready);
        }
        progress.active()?;
        progress.received.store(0, Ordering::Release);
    }
    let mut temp = NamedTempFile::new_in(root).context("无法创建临时更新文件。")?;
    let source = get(&ready.installer)?;
    verify_stream(source, &mut temp, &ready.installer, progress)?;
    temp.as_file().sync_all()?;
    mark_origin(temp.path())?;
    progress.active()?;
    temp.persist(&ready.path)
        .context("无法保存更新，请检查下载目录后重试。")?;
    Ok(ready)
}

pub(super) fn fetch(expected: &Version, progress: &Progress) -> Result<Ready> {
    // Never let the local daily-check record supply a URL, a filename or a digest.
    let release = github::latest()?;
    ensure!(
        release.version == *expected && *expected > super::current(),
        "发布版本已变化，请重新检查更新。"
    );
    let installer = release
        .installer
        .context("此版本没有可校验的对应安装包，请查看 GitHub 发布页。")?;
    stage(&cache_dir(), installer, progress, |installer| {
        let response = installer.open()?;
        Ok(Box::new(response.into_body().into_reader()))
    })
}

// Preserve OS download-origin protections. Updates use the normal interactive
// system installer, never a silent replacement or an elevation script.
#[cfg(windows)]
fn mark_origin(path: &Path) -> Result<()> {
    let mut stream = path.as_os_str().to_owned();
    stream.push(":Zone.Identifier");
    fs::write(
        stream,
        b"[ZoneTransfer]\r\nZoneId=3\r\nHostUrl=https://github.com/BangBangLab/Rabbit/releases\r\n",
    )
    .context("无法记录安装包的互联网来源。")
}

#[cfg(target_os = "macos")]
fn mark_origin(path: &Path) -> Result<()> {
    let ts = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_secs();
    let status = std::process::Command::new("/usr/bin/xattr")
        .args([
            "-w",
            "com.apple.quarantine",
            &format!("0081;{ts:x};Rabbit;"),
        ])
        .arg(path)
        .status()?;
    ensure!(status.success(), "无法记录安装包的互联网来源。");
    Ok(())
}
#[cfg(not(any(windows, target_os = "macos")))]
fn mark_origin(_: &Path) -> Result<()> {
    Ok(())
}

pub(super) fn launch(ready: &Ready) -> Result<()> {
    use std::process::Command;
    #[cfg(windows)]
    let mut cmd = {
        let root = std::env::var_os("SystemRoot").context("无法定位 Windows 安装程序。")?;
        let mut cmd = Command::new(Path::new(&root).join("System32/msiexec.exe"));
        cmd.arg("/i");
        cmd
    };
    #[cfg(target_os = "macos")]
    let mut cmd = Command::new("/usr/bin/open");
    #[cfg(not(any(windows, target_os = "macos")))]
    let mut cmd = Command::new("/usr/bin/xdg-open");
    let mut process = cmd
        .arg(&ready.path)
        .spawn()
        .context("无法启动系统安装程序，请通过发布页手动安装。")?;
    std::thread::spawn(move || {
        let _ = process.wait();
    });
    Ok(())
}

#[cfg(test)]
mod tests;
