//! Only the system package installer is elevated. The waiting worker and
//! relaunched editor always run as the original desktop user.
use super::Status;
use anyhow::{Context, Result};
use std::path::{Path, PathBuf};
#[cfg(not(windows))]
use std::process::Command;

pub(super) fn preflight() -> Result<()> {
    #[cfg(not(any(windows, target_os = "macos")))]
    anyhow::ensure!(
        Path::new("/usr/bin/pkexec").is_file() && Path::new("/usr/bin/dpkg").is_file(),
        tr!("自动安装需要 pkexec 和 dpkg，请从发行说明下载适合此系统的软件包。")
    );
    Ok(())
}

#[cfg(windows)]
pub(super) fn install(package: &Path) -> Result<Status> {
    let code = rabbit_windows::install_msi(package).context(tr!("无法启动 Windows Installer。"))?;
    Ok(match code {
        0 => Status::Installed,
        3010 => Status::RestartSystem,
        1223 | 1602 => Status::Cancelled,
        _ => Status::Failed,
    })
}

#[cfg(target_os = "macos")]
pub(super) fn install(package: &Path) -> Result<Status> {
    // Pass the file as an argument, not part of the program text. AppleScript
    // quotes the path and asks Authorization Services to run only installer.
    let action = r#"on run argv
        try
            set pkg to quoted form of (item 1 of argv)
            do shell script "/usr/sbin/installer -pkg " & pkg & " -target /" with administrator privileges
            return "installed"
        on error number -128
            return "cancelled"
        end try
    end run"#;
    let result = Command::new("/usr/bin/osascript")
        .args(["-e", action])
        .arg(package)
        .output()
        .context(tr!("无法打开 macOS 授权窗口。"))?;
    Ok(
        match (
            result.status.success(),
            String::from_utf8_lossy(&result.stdout).trim(),
        ) {
            (true, "installed") => Status::Installed,
            (true, "cancelled") => Status::Cancelled,
            _ => Status::Failed,
        },
    )
}

#[cfg(not(any(windows, target_os = "macos")))]
pub(super) fn install(package: &Path) -> Result<Status> {
    let result = Command::new("/usr/bin/pkexec")
        .args(["--disable-internal-agent", "/usr/bin/dpkg", "--install"])
        .arg(package)
        .status()
        .context(tr!("无法启动系统授权，请检查是否已安装 PolicyKit。"))?;
    Ok(match result.code() {
        Some(0) => Status::Installed,
        Some(126) => Status::Cancelled,
        _ => Status::Failed,
    })
}

pub(super) fn installed_editor() -> Option<PathBuf> {
    #[cfg(windows)]
    let path = PathBuf::from(std::env::var_os("ProgramFiles")?)
        .join("Rabbit Markdown")
        .join("Rabbit.exe");
    #[cfg(target_os = "macos")]
    let path = PathBuf::from("/Applications/Rabbit.app/Contents/MacOS/rabbit");
    #[cfg(not(any(windows, target_os = "macos")))]
    let path = PathBuf::from("/usr/bin/rabbit");
    path.is_file().then_some(path)
}

#[cfg(all(test, windows))]
#[test]
#[ignore = "real MSI installation only during the disposable runner's upgrade step"]
fn hosted_windows_msi_upgrade() {
    let Some(path) = std::env::var_os("RABBIT_HOSTED_UPGRADE_MSI") else {
        return;
    };
    assert_eq!(
        std::env::var("RUNNER_ENVIRONMENT").as_deref(),
        Ok("github-hosted")
    );
    let path = Path::new(&path);
    let version = super::current();
    let name = crate::app::updates::release::file_name(&version, "windows", std::env::consts::ARCH)
        .unwrap();
    assert_eq!(path.file_name(), Some(std::ffi::OsStr::new(&name)));
    assert!(
        path.canonicalize().unwrap().starts_with(
            std::env::current_dir()
                .unwrap()
                .join(".work")
                .canonicalize()
                .unwrap()
        )
    );
    assert!(matches!(
        install(path).unwrap(),
        Status::Installed | Status::RestartSystem
    ));
    assert!(installed_editor().is_some());
}
