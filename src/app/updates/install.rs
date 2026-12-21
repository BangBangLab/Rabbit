//! Installation is a two-phase handoff. The unprivileged child holds the
//! verified package, but cannot start the OS installer until the editor has
//! both committed the operation and exited. A cancelled dialog drops the pipe.
mod pipe;
mod system;

use super::{
    current,
    download::{self, Progress, Ready},
    release,
};
use crate::app::{Rabbit, resume::Snapshot};
use anyhow::{Context, Result, ensure};
use eframe::egui::ViewportBuilder;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{fs::File, io, path::PathBuf, process::ChildStdin};

#[derive(Serialize, Deserialize)]
struct Request {
    version: String,
    size: u64,
    digest: [u8; 32],
    previous: PathBuf,
    workspace: Snapshot,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
enum Status {
    Installed,
    RestartSystem,
    Cancelled,
    Failed,
}

#[derive(Serialize, Deserialize)]
struct Reopen {
    version: String,
    status: Status,
    workspace: Snapshot,
    #[cfg(windows)]
    worker_name: String,
}

#[derive(Default)]
pub(crate) struct Startup(Option<Reopen>);

impl Startup {
    pub(crate) fn viewport(&self, viewport: ViewportBuilder) -> ViewportBuilder {
        let Some(data) = &self.0 else {
            return viewport;
        };
        viewport
            .with_inner_size(data.workspace.size)
            .with_maximized(data.workspace.maximized)
            .with_fullscreen(data.workspace.fullscreen)
    }

    pub(in crate::app) fn restarting(&self) -> bool {
        self.0.is_some()
    }

    pub(in crate::app) fn restore(self, app: &mut Rabbit) {
        if let Some(data) = self.0 {
            app.begin_restart(data.workspace);
            match data.status {
                Status::Installed if data.version == current().to_string() => {
                    app.notice(msg!("已更新到 {0}", data.version));
                }
                Status::Cancelled => app.notice(tr!("已取消安装")),
                Status::RestartSystem => app.notice(tr!("安装完成，请重启系统以完成更新。")),
                _ => app.notice(tr!("更新未完成，请在偏好设置里重试。")),
            }
        }
    }
}

pub(crate) fn startup() -> Option<Startup> {
    let phase = pipe::phase();
    if phase.is_some() && super::Channel::default() == super::Channel::Store {
        return None;
    }
    match phase.as_deref() {
        Some(pipe::WORKER) => {
            if let Err(error) = run_worker() {
                eprintln!("Rabbit update: {error}");
            }
            None
        }
        Some(pipe::REOPEN) => {
            let data: Reopen = pipe::read(&mut io::stdin().lock()).ok()?;
            pipe::ready().ok()?;
            #[cfg(windows)]
            cleanup_worker(data.worker_name.clone());
            Some(Startup(Some(data)))
        }
        _ => Some(Startup::default()),
    }
}

pub(super) struct Pending {
    input: Option<ChildStdin>,
    #[cfg(windows)]
    _copy: tempfile::TempPath,
}

impl Pending {
    pub(super) fn commit(mut self) -> Result<()> {
        pipe::commit(self.input.take().context(tr!("缺少更新进程。"))?)
    }
}

#[cfg(windows)]
impl Drop for Pending {
    fn drop(&mut self) {
        // Cancelled before shutdown. Close the pipe, then allow the worker
        // time to release its executable before cleaning the private cache.
        if let Some(input) = self.input.take() {
            drop(input);
            if let Some(name) = self._copy.file_name() {
                cleanup_worker(name.to_string_lossy().into_owned());
            }
        }
    }
}

pub(super) fn prepare(
    ready: Ready,
    version: String,
    workspace: Snapshot,
    progress: &Progress,
) -> Result<Pending> {
    ready.verify(progress)?;
    system::preflight()?;
    let previous = std::env::current_exe()?;
    let request = Request {
        size: ready.installer.size,
        digest: ready.installer.digest,
        version,
        previous,
        workspace,
    };
    #[cfg(windows)]
    let copy = {
        // An installed .exe cannot be replaced while it is running on Windows.
        let mut out = tempfile::Builder::new()
            .prefix("Rabbit-restart-")
            .rand_bytes(12)
            .suffix(".exe")
            .tempfile_in(download::cache_dir())?;
        io::copy(&mut File::open(&request.previous)?, &mut out)?;
        out.into_temp_path()
    };
    #[cfg(windows)]
    let worker = copy.as_ref();
    #[cfg(not(windows))]
    let worker = request.previous.as_path();
    progress.active()?;
    let input = pipe::launch(worker, pipe::WORKER, &request)?;
    Ok(Pending {
        input: Some(input),
        #[cfg(windows)]
        _copy: copy,
    })
}

// Restrict cleanup to a single temporary helper created in our own cache.
#[cfg(windows)]
fn cleanup_worker(name: String) {
    let Some(id) = name
        .strip_prefix("Rabbit-restart-")
        .and_then(|s| s.strip_suffix(".exe"))
    else {
        return;
    };
    if id.len() != 12 || !id.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return;
    }
    let path = download::cache_dir().join(name);
    std::thread::spawn(crate::app::i18n::worker(move || {
        for _ in 0..40 {
            if std::fs::remove_file(&path).is_ok() || !path.exists() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
    }));
}

fn verified_package(request: &Request) -> Result<(PathBuf, File)> {
    let version = release::stable(&request.version).context(tr!("无效的更新版本。"))?;
    ensure!(
        version > current() && (1..=release::MAX_DOWNLOAD).contains(&request.size),
        tr!("无效的安装包。")
    );
    let name = release::file_name(&version, std::env::consts::OS, std::env::consts::ARCH)
        .context(tr!("不支持此平台。"))?;
    let path = download::cache_dir().join(name);
    ensure!(
        path.is_absolute() && path.symlink_metadata()?.is_file(),
        tr!("安装包已变化。")
    );
    let mut options = File::options();
    options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.share_mode(1); // FILE_SHARE_READ, held through the MSI transaction.
    }
    let mut guard = options.open(&path)?;
    ensure!(
        guard.metadata()?.len() == request.size,
        tr!("安装包大小已变化。")
    );
    let mut hash = Sha256::new();
    let n = io::copy(&mut guard, &mut hash)?;
    ensure!(
        n == request.size && <[u8; 32]>::from(hash.finalize()) == request.digest,
        tr!("安装包未通过校验。")
    );
    Ok((path, guard))
}

fn run_worker() -> Result<()> {
    let mut input = io::stdin().lock();
    let request: Request = pipe::read(&mut input)?;
    let (package, _guard) = verified_package(&request)?;
    pipe::ready()?;
    if !pipe::committed(&mut input) {
        return Ok(());
    }
    let status = system::install(&package).unwrap_or(Status::Failed);
    let restart = Reopen {
        status,
        version: request.version,
        workspace: request.workspace,
        #[cfg(windows)]
        worker_name: std::env::current_exe()?
            .file_name()
            .context(tr!("更新位置无效。"))?
            .to_string_lossy()
            .into_owned(),
    };
    if matches!(status, Status::Installed | Status::RestartSystem)
        && let Some(updated) = system::installed_editor()
        && pipe::launch(&updated, pipe::REOPEN, &restart).is_ok()
    {
        return Ok(());
    }
    // UAC cancellation, failed installation, or unavailable new application.
    // The old editor can still reopen its documents with the original privileges.
    pipe::launch(&request.previous, pipe::REOPEN, &restart)?;
    Ok(())
}
