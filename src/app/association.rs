//! Default-editor consent and OS-specific handoff. The OS owns the actual
//! association. The preference only records that the question was answered.
use super::{Dialog, Rabbit, jobs::Message};
#[cfg(target_os = "macos")]
use eframe::egui::{Context, Id};
use std::path::Path;

#[cfg(target_os = "macos")]
pub(crate) fn listen(ctx: Context) -> rabbit_macos::OpenDocuments {
    rabbit_macos::OpenDocuments::listen(move |path| {
        ctx.data_mut(|data| {
            data.get_temp_mut_or_default::<Vec<std::path::PathBuf>>(Id::unique("finder-documents"))
                .push(path);
        });
        ctx.request_repaint();
    })
}

#[cfg(target_os = "macos")]
pub(super) fn finder_documents(ctx: &Context) -> Vec<std::path::PathBuf> {
    ctx.data_mut(|data| data.remove_temp(Id::unique("finder-documents")))
        .unwrap_or_default()
}

fn installed(exe: &Path) -> bool {
    #[cfg(target_os = "linux")]
    return exe == Path::new("/usr/lib/rabbit-markdown/rabbit");
    #[cfg(target_os = "macos")]
    {
        // A ZIP unpacked into Downloads is still portable. Only request an
        // association after the app is moved into an Applications folder.
        let in_applications = exe.starts_with("/Applications")
            || std::env::home_dir().is_some_and(|home| exe.starts_with(home.join("Applications")));
        in_applications && exe.ends_with("Contents/MacOS/rabbit")
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    {
        // Windows EXE and MSI use the same finish-page checkbox.
        let _ = exe;
        false
    }
}

pub(super) fn prompt(seen: bool) -> Option<Dialog> {
    if !seen && std::env::current_exe().is_ok_and(|exe| installed(&exe)) {
        Some(Dialog::DefaultEditor(true))
    } else {
        None
    }
}

pub(super) fn explanation() -> &'static str {
    if cfg!(windows) {
        "Windows 需要你在系统设置中确认。请选择 Rabbit Markdown，并将 .md 和 .markdown 的打开方式设为 Rabbit。"
    } else if cfg!(target_os = "macos") {
        "以后在访达中双击 .md 和 .markdown 文稿，就能用 Rabbit 打开。请在 macOS 提示时确认更改。"
    } else {
        "以后在文件管理器里双击 Markdown 文稿，就能用 Rabbit 打开。只更改当前用户的 Markdown 打开方式。"
    }
}

impl Rabbit {
    pub(super) fn answer_default_editor(&mut self, accepted: bool) {
        self.prefs.default_editor_prompt_seen = true;
        self.persist();
        if !accepted || !self.interactive {
            return;
        }
        let send = self.send.clone();
        let ctx = self.ctx.clone();
        request(move |outcome| {
            let _ = send.send(Message::DefaultEditor(outcome));
            ctx.request_repaint();
        });
    }
}

type Outcome = Result<&'static str, String>;

#[cfg(windows)]
fn request(done: impl Fn(Outcome)) {
    let launch = || -> std::io::Result<()> {
        let windows = std::env::var_os("SystemRoot").ok_or_else(|| {
            std::io::Error::new(std::io::ErrorKind::NotFound, "找不到 Windows 目录")
        })?;
        // This opens a system confirmation page. Never write UserChoice.
        let mut settings = std::process::Command::new(Path::new(&windows).join("explorer.exe"))
            .arg("ms-settings:defaultapps?registeredAppMachine=Rabbit%20Markdown")
            .spawn()?;
        std::thread::spawn(move || {
            let _ = settings.wait();
        });
        Ok(())
    };
    done(
        launch()
            .map(|_| "请在 Windows 默认应用中确认 Markdown 的打开方式。")
            .map_err(|error| format!("请在“设置 → 应用 → 默认应用”中选择 Rabbit。{error}")),
    );
}

#[cfg(target_os = "macos")]
fn request(done: impl Fn(Outcome) + Send + Sync + 'static) {
    if !std::env::current_exe().is_ok_and(|exe| installed(&exe)) {
        done(Err(
            "请先把 Rabbit.app 移到应用程序文件夹，重新打开后再设置。".into(),
        ));
        return;
    }
    rabbit_macos::request_default(move |changed| {
        done(if changed {
            Ok("已将 Rabbit 设为默认 Markdown 编辑器。")
        } else {
            Err("未更改默认编辑器。也可在访达里选中 .md 文稿，打开“显示简介 → 打开方式”，选择 Rabbit 后点“全部更改”。".into())
        });
    });
}

#[cfg(not(any(windows, target_os = "macos")))]
fn request(done: impl Fn(Outcome) + Send + 'static) {
    std::thread::spawn(move || done(set_mime_handler()));
}

#[cfg(not(any(windows, target_os = "macos")))]
fn set_mime_handler() -> Outcome {
    const DESKTOP: &str = "rabbit-markdown.desktop";
    const MIME: &str = "text/markdown";
    let desktop = Path::new("/usr/share/applications").join(DESKTOP);
    if !desktop.is_file() {
        return Err(
            "请先安装 Rabbit 的 DEB 包，或在文件管理器中右键点击 .md 文稿，选择“打开方式”。".into(),
        );
    }
    let xdg = |args: &[&str]| {
        std::process::Command::new("/usr/bin/xdg-mime")
            .args(args)
            .output()
            .map_err(|e| format!("无法启动 xdg-mime。{e}"))
    };
    let set = xdg(&["default", DESKTOP, MIME])?;
    let query = xdg(&["query", "default", MIME])?;
    if set.status.success()
        && query.status.success()
        && String::from_utf8_lossy(&query.stdout).trim() == DESKTOP
    {
        Ok("已将 Rabbit 设为默认 Markdown 编辑器。")
    } else {
        Err(
            "系统没有确认更改。请在文件管理器中右键点击 .md 文稿，在“打开方式”中选择 Rabbit。"
                .into(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prompt_is_one_time_and_declining_keeps_editor_state() {
        let mut app = Rabbit::build(Default::default(), false);
        assert!(!app.prefs.default_editor_prompt_seen);
        app.apply(super::super::Cmd::DefaultEditor);
        assert!(matches!(
            app.dialog.take(),
            Some(Dialog::DefaultEditor(true))
        ));
        let revision = app.tab().edit.revision;
        app.answer_default_editor(false);
        assert!(app.prefs.default_editor_prompt_seen);
        assert!(prompt(true).is_none());
        assert_eq!(app.tab().edit.revision, revision);
        assert!(app.recv.try_recv().is_err());
        assert!(!installed(Path::new("/tmp/Rabbit/rabbit")));
        #[cfg(target_os = "linux")]
        assert!(installed(Path::new("/usr/lib/rabbit-markdown/rabbit")));
        #[cfg(target_os = "macos")]
        {
            assert!(installed(Path::new(
                "/Applications/Rabbit.app/Contents/MacOS/rabbit"
            )));
            assert!(!installed(Path::new(
                "/Volumes/Rabbit/Rabbit.app/Contents/MacOS/rabbit"
            )));
            assert!(!installed(Path::new(
                "/Users/example/Downloads/Rabbit/Rabbit.app/Contents/MacOS/rabbit"
            )));
            if let Some(home) = std::env::home_dir() {
                assert!(installed(
                    &home.join("Applications/Rabbit.app/Contents/MacOS/rabbit")
                ));
            }
        }
    }
}
