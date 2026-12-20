//! Stage only an explicitly requested update. Use a private app cache,
//! verify every byte before publication and recheck at installer handoff.
mod transfer;
use super::{
    release::{self, Installer, Source},
    transport::Transfer,
};
use anyhow::{Context, Result, ensure};
use semver::Version;
use std::{
    fs::{self, File},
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
        transfer::verify(file, &self.installer, progress)
    }
}

fn stage(
    root: &Path,
    installer: Installer,
    progress: &Progress,
    get: impl FnMut(&Installer, u64) -> Result<Transfer>,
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
    transfer::download(temp.as_file_mut(), &ready.installer, progress, get)?;
    temp.as_file().sync_all()?;
    mark_origin(temp.path(), ready.installer.source)?;
    progress.active()?;
    temp.persist(&ready.path)
        .context("无法保存更新，请检查下载目录后重试。")?;
    Ok(ready)
}

pub(super) fn fetch(expected: &Version, progress: &Progress) -> Result<Ready> {
    ensure!(*expected > super::current(), "请重新检查更新。");
    fetch_from(
        &cache_dir(),
        progress,
        |source| release::installer(source, expected),
        Installer::open,
    )
}

fn fetch_from(
    dir: &Path,
    progress: &Progress,
    resolve: impl Fn(Source) -> Result<Installer>,
    mut get: impl FnMut(&Installer, u64) -> Result<Transfer>,
) -> Result<Ready> {
    progress.active()?;
    let mut mirror = None;
    if let Ok(installer) = resolve(Source::Gitee) {
        match stage(dir, installer.clone(), progress, &mut get) {
            Ok(ready) => return Ok(ready),
            // A local file error will not improve by changing servers.
            Err(e) if e.is::<std::io::Error>() => return Err(e),
            Err(_) => mirror = Some(installer),
        }
    }

    // Start with a fresh file on fallback. Never mix parts or accept a
    // different installer for the version already shown to the user.
    progress.active()?;
    progress.received.store(0, Ordering::Release);
    progress.total.store(0, Ordering::Release);
    let primary = resolve(Source::GitHub)?;
    if let Some(other) = mirror {
        ensure!(
            other.name == primary.name
                && other.size == primary.size
                && other.digest == primary.digest,
            "两个来源的安装包不一致，请稍后重试。"
        );
    }
    stage(dir, primary, progress, get)
}

// Preserve OS download-origin protections. Updates use the normal interactive
// system installer, never a silent replacement or an elevation script.
#[cfg(windows)]
fn mark_origin(path: &Path, source: Source) -> Result<()> {
    let mut stream = path.as_os_str().to_owned();
    stream.push(":Zone.Identifier");
    fs::write(
        stream,
        format!(
            "[ZoneTransfer]\r\nZoneId=3\r\nHostUrl={}\r\n",
            source.releases()
        ),
    )
    .context("无法记录安装包的互联网来源。")
}

#[cfg(target_os = "macos")]
fn mark_origin(path: &Path, _: Source) -> Result<()> {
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
fn mark_origin(_: &Path, _: Source) -> Result<()> {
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
