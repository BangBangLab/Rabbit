use super::*;
use crate::app::updates::github;
use sha2::{Digest, Sha256};
use std::{io::Cursor, sync::Mutex};

fn installer() -> Installer {
    Installer {
        name: "Rabbit-1.0.1-example.pkg".to_string(),
        size: 7,
        digest: Sha256::digest(b"fixture").into(),
        source: Source::GitHub,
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
        let mut speed = super::Speed::default();
        let now = std::time::Instant::now();
        speed.observe(36 * 1024 * 1024, now - std::time::Duration::from_secs(1));
        speed.observe(37 * 1024 * 1024, now);
        self.work = Some(Work {
            task: Task::Download,
            progress,
            speed,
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

fn body(data: &'static [u8]) -> Result<Transfer> {
    Ok(Transfer {
        range: None,
        reader: Box::new(Cursor::new(data)),
    })
}

#[test]
fn an_interrupted_download_resumes_or_restarts_if_the_server_ignores_range() {
    for supports_range in [true, false] {
        let dir = tempfile::tempdir().unwrap();
        let offsets = Mutex::new(vec![]);
        let ready = stage(dir.path(), installer(), &Progress::default(), |_, range| {
            offsets.lock().unwrap().push(range.start);
            match range.start {
                0 => body(b"fix"),
                3 if supports_range => Ok(Transfer {
                    range: Some(range),
                    reader: Box::new(Cursor::new(b"ture")),
                }),
                3 => body(b"fixture"),
                _ => panic!("wrong byte range"),
            }
        })
        .unwrap();
        assert_eq!(offsets.into_inner().unwrap(), [0, 3]);
        assert_eq!(fs::read(ready.path).unwrap(), b"fixture");
    }
}

#[test]
fn fallback_starts_a_new_file_and_preserves_the_expected_digest() {
    for mismatch in [true, false] {
        let dir = tempfile::tempdir().unwrap();
        let attempts = Mutex::new(vec![]);
        let result = fetch_from(
            dir.path(),
            &Progress::default(),
            |source| {
                let mut file = installer();
                file.source = source;
                if mismatch && source == Source::GitHub {
                    file.digest = [0xff; 32];
                }
                Ok(file)
            },
            |file, range| {
                attempts.lock().unwrap().push((file.source, range.start));
                match (file.source, range.start) {
                    (Source::Gitee, 0) => body(b"bad"),
                    (Source::Gitee, 3) => anyhow::bail!("connection reset"),
                    (Source::GitHub, 0) => body(b"fixture"),
                    _ => panic!("unexpected request"),
                }
            },
        );
        let attempts = attempts.into_inner().unwrap();
        if mismatch {
            assert!(result.is_err());
            assert_eq!(attempts.len(), 2);
            assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
        } else {
            let ready = result.unwrap();
            assert_eq!(attempts.len(), 3);
            assert_eq!(fs::read(&ready.path).unwrap(), b"fixture");
            ready.verify(&Progress::default()).unwrap();
        }
    }
}

#[test]
fn working_gitee_mirror_and_cancelled_downloads_do_not_contact_github() {
    for cancel in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let progress = Progress::default();
        let result = fetch_from(
            dir.path(),
            &progress,
            |source| {
                assert_eq!(source, Source::Gitee);
                Ok(Installer {
                    source,
                    ..installer()
                })
            },
            |_, _| {
                progress.cancel.store(cancel, Ordering::Release);
                body(b"fixture")
            },
        );
        if cancel {
            assert!(result.is_err());
            assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
        } else {
            let ready = result.unwrap();
            assert_eq!(fs::read(&ready.path).unwrap(), b"fixture");
            #[cfg(windows)]
            {
                let mut stream = ready.path.into_os_string();
                stream.push(":Zone.Identifier");
                let zone = fs::read_to_string(stream).unwrap();
                assert!(zone.contains("ZoneId=3") && zone.contains(Source::Gitee.releases()));
            }
        }
    }
}

#[test]
fn verified_file_is_reused_and_tampering_is_detected_before_installation() {
    let dir = tempfile::tempdir().unwrap();
    let progress = Progress::default();
    let ready = stage(dir.path(), installer(), &progress, |_, _| body(b"fixture")).unwrap();
    assert_eq!(progress.received.load(Ordering::Acquire), 7);
    assert_eq!(fs::read(&ready.path).unwrap(), b"fixture");
    let cached = stage(dir.path(), installer(), &progress, |_, _| {
        panic!("should reuse verified file")
    })
    .unwrap();
    assert_eq!(cached.path, ready.path);
    fs::write(&ready.path, b"changed").unwrap();
    assert!(ready.verify(&progress).is_err());
    let fresh = stage(dir.path(), installer(), &progress, |_, _| body(b"fixture")).unwrap();
    assert_eq!(fs::read(fresh.path).unwrap(), b"fixture");
}

#[test]
fn wrong_size_wrong_digest_cancellation_and_interrupted_transfers_publish_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let progress = Progress::default();
    for data in [b"short".as_slice(), b"too long", b"unknown"] {
        assert!(stage(dir.path(), installer(), &progress, |_, _| body(data)).is_err());
    }
    assert!(
        stage(dir.path(), installer(), &progress, |_, _| anyhow::bail!(
            "offline"
        ))
        .is_err()
    );
    assert!(
        stage(dir.path(), installer(), &progress, |_, _| {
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
    let ready = stage(dir.path(), installer, &progress, transport::downloads()).unwrap();
    ready.verify(&progress).unwrap();
}

#[test]
#[ignore = "download the public Gitee installer and verify against GitHub without installing"]
fn live_gitee_installer_matches_github() {
    let dir = tempfile::tempdir().unwrap();
    let primary = github::latest().unwrap();
    let mirror = crate::app::updates::gitee::release(&primary.version)
        .unwrap()
        .installer
        .unwrap();
    let original = primary.installer.unwrap();
    assert_eq!(mirror.name, original.name);
    assert_eq!(mirror.digest, original.digest);
    assert_eq!(mirror.size, original.size);
    let progress = Progress::default();
    let ready = stage(dir.path(), mirror, &progress, transport::downloads()).unwrap();
    ready.verify(&progress).unwrap();
}

#[test]
fn last_check_requires_the_installer_to_still_match_the_authenticated_release() {
    let dir = tempfile::tempdir().unwrap();
    let ready = stage(dir.path(), installer(), &Progress::default(), |_, _| {
        body(b"fixture")
    })
    .unwrap();
    ready.verify(&Progress::default()).unwrap();
    fs::write(&ready.path, b"changed").unwrap();
    // The final worker must fail before launching any process, even when
    // the file still has the expected size and was valid at staging time.
    let mut app = crate::app::Rabbit::build(eframe::egui::Context::default(), false);
    app.updates.sample("999.0.0");
    app.updates.ready = Some(ready);
    app.updates.restart = true;
    let snapshot = app.restart_snapshot().unwrap();
    app.updates.prepare_install(&app.ctx, snapshot);
    let start = std::time::Instant::now();
    while app.updates.work.is_some() {
        assert!(start.elapsed().as_secs() < 5);
        assert!(app.updates.poll().is_none());
        std::thread::yield_now();
    }
    assert!(app.updates.ready.is_none());
    assert!(!app.updates.restart);
    assert!(app.updates.problem.as_deref().unwrap().contains("SHA-256"));
}
