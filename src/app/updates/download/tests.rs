use super::*;
use std::io::Cursor;

fn installer() -> Installer {
    Installer {
        name: "Rabbit-1.0.1-example.pkg".to_string(),
        size: 7,
        digest: Sha256::digest(b"fixture").into(),
        url: String::new(),
    }
}

// Feed the real progress and completion messages to the off-screen UI. The
// inert fixture is never executable and no network or installer is involved.
impl crate::app::updates::Updates {
    pub(in crate::app) fn sample_transfer(&mut self) -> impl FnOnce() + use<> {
        use crate::app::updates::{Outcome, Task, Work};
        use std::sync::mpsc;
        let (sender, result) = mpsc::channel();
        let progress = std::sync::Arc::new(Progress::default());
        progress.total.store(80 * 1024 * 1024, Ordering::Release);
        progress.received.store(37 * 1024 * 1024, Ordering::Release);
        self.work = Some(Work {
            task: Task::Download,
            progress,
            result,
        });
        move || {
            let ready = Ready {
                path: PathBuf::new(),
                installer: installer(),
            };
            assert!(sender.send(Ok(Outcome::Staged(ready))).is_ok());
        }
    }
}

fn body(data: &'static [u8]) -> Result<Box<dyn Read>> {
    Ok(Box::new(Cursor::new(data)))
}

#[test]
fn verified_file_is_reused_and_tampering_is_detected_before_installation() {
    let dir = tempfile::tempdir().unwrap();
    let progress = Progress::default();
    let ready = stage(dir.path(), installer(), &progress, |_| body(b"fixture")).unwrap();
    assert_eq!(progress.received.load(Ordering::Acquire), 7);
    assert_eq!(fs::read(&ready.path).unwrap(), b"fixture");
    let cached = stage(dir.path(), installer(), &progress, |_| {
        panic!("should reuse verified file")
    })
    .unwrap();
    assert_eq!(cached.path, ready.path);
    fs::write(&ready.path, b"changed").unwrap();
    assert!(ready.verify(&progress).is_err());
    let fresh = stage(dir.path(), installer(), &progress, |_| body(b"fixture")).unwrap();
    assert_eq!(fs::read(fresh.path).unwrap(), b"fixture");
}

#[test]
fn wrong_size_wrong_digest_cancellation_and_interrupted_transfers_publish_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let progress = Progress::default();
    for data in [b"short".as_slice(), b"too long", b"unknown"] {
        assert!(stage(dir.path(), installer(), &progress, |_| body(data)).is_err());
    }
    assert!(
        stage(dir.path(), installer(), &progress, |_| anyhow::bail!(
            "offline"
        ))
        .is_err()
    );
    assert!(
        stage(dir.path(), installer(), &progress, |_| {
            progress.cancel.store(true, Ordering::Release);
            body(b"fixture")
        })
        .is_err()
    );
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
}

#[test]
#[ignore = "download and verify a public Rabbit installer, without executing it"]
fn live_installer_digest_and_size_match_github() {
    let dir = tempfile::tempdir().unwrap();
    let installer = github::latest().unwrap().installer.unwrap();
    let progress = Progress::default();
    let ready = stage(dir.path(), installer, &progress, |installer| {
        Ok(Box::new(installer.open()?.into_body().into_reader()))
    })
    .unwrap();
    ready.verify(&progress).unwrap();
}

#[test]
fn last_check_requires_the_installer_to_still_match_the_authenticated_release() {
    use crate::app::updates::Updates;
    let dir = tempfile::tempdir().unwrap();
    let ctx = eframe::egui::Context::default();
    let ready = stage(dir.path(), installer(), &Progress::default(), |_| {
        body(b"fixture")
    })
    .unwrap();
    let mut state = Updates {
        ready: Some(ready.clone()),
        ..Default::default()
    };
    let verify = |state: &mut Updates| {
        state.prepare_install(&ctx);
        let start = std::time::Instant::now();
        while state.work.is_some() {
            assert!(start.elapsed().as_secs() < 5);
            if let Some(verified) = state.poll() {
                return Some(verified.path);
            }
            std::thread::yield_now();
        }
        None
    };
    assert_eq!(verify(&mut state).as_deref(), Some(ready.path.as_path()));
    fs::write(ready.path, b"changed").unwrap();
    assert_eq!(verify(&mut state), None);
    assert!(state.ready.is_none());
    assert!(state.problem.as_deref().unwrap().contains("SHA-256"));
}
