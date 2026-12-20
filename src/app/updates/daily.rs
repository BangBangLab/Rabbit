//! A background check is claimed once per local calendar day, across app
//! instances. Only version hints are cached, never trusted installer metadata.
use super::github::{self, Release};
use anyhow::Result;
use semver::Version;
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Seek, Write},
    path::Path,
};

#[derive(Default, Serialize, Deserialize)]
struct Record {
    day: String,
    version: Option<String>,
    success: bool,
}

impl Record {
    fn read(file: &mut File) -> Self {
        serde_json::from_reader(file.take(2048)).unwrap_or_default()
    }
    fn save(&self, file: &mut File) -> Result<()> {
        file.rewind()?;
        file.set_len(0)?;
        serde_json::to_writer(&mut *file, self)?;
        file.flush()?;
        Ok(())
    }
    fn report(&self, error: Option<String>) -> Report {
        Report {
            day: self.day.clone(),
            version: self.version.as_deref().and_then(github::stable),
            error: error
                .or_else(|| (!self.success).then(|| "今天未能连接 GitHub，可手动重试。".into())),
        }
    }
}

#[derive(Default)]
pub(super) struct Report {
    pub day: String,
    pub version: Option<Version>,
    pub error: Option<String>,
}

fn journal(dir: &Path) -> Result<File> {
    fs::create_dir_all(dir)?;
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.join("update-check.json"))?;
    file.lock()?;
    Ok(file)
}

pub(super) fn check(forced: bool) -> Report {
    let today = chrono::Local::now().date_naive().to_string();
    run(
        &rabbit_markdown::storage::config_dir(),
        today,
        forced,
        github::latest,
    )
}

fn run(dir: &Path, today: String, forced: bool, check: impl FnOnce() -> Result<Release>) -> Report {
    // Do not silently check on every startup on read-only installations.
    let mut file = journal(dir).ok();
    let mut record = file.as_mut().map(Record::read).unwrap_or_default();
    if !forced && record.day == today {
        return record.report(None);
    }
    record.day = today;
    record.success = false;
    let stored = file.as_mut().is_some_and(|f| record.save(f).is_ok());
    if !stored && !forced {
        return record.report(Some("无法记录检查日期，请手动检查更新。".into()));
    }
    match check() {
        Ok(release) => {
            record.version = Some(release.version.to_string());
            record.success = true;
            if let Some(file) = file.as_mut() {
                let _ = record.save(file);
            }
            record.report(None)
        }
        Err(e) => record.report(Some(e.to_string())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn available() -> Result<Release> {
        Ok(Release {
            version: Version::new(1, 2, 3),
            installer: None,
        })
    }

    #[test]
    fn check_once_per_day_including_on_failures_and_allow_manual_retry() {
        let dir = tempfile::tempdir().unwrap();
        let run_at = |day: &str, forced: bool, f: fn() -> Result<Release>| {
            run(dir.path(), day.into(), forced, f)
        };
        assert!(run_at("2026-12-19", false, available).error.is_none());
        let cached = run_at("2026-12-19", false, || panic!("unexpected second check"));
        assert_eq!(cached.version, Some(Version::new(1, 2, 3)));
        let offline = run_at("2026-12-20", false, || anyhow::bail!("offline"));
        assert_eq!(offline.version, cached.version);
        assert!(offline.error.is_some());
        assert!(
            run_at("2026-12-20", false, || panic!("unexpected retry"))
                .error
                .is_some()
        );
        assert!(run_at("2026-12-20", true, available).error.is_none());
        assert!(
            run_at("2026-12-20", false, || panic!("already checked"))
                .error
                .is_none()
        );
        assert!(run_at("2026-12-21", false, available).error.is_none());
    }

    #[test]
    fn concurrent_launches_share_one_check_and_a_corrupt_journal_recovers() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("update-check.json"), "{").unwrap();
        let count = AtomicUsize::new(0);
        std::thread::scope(|scope| {
            for _ in 0..3 {
                scope.spawn(|| {
                    let result = run(dir.path(), "2026-12-20".into(), false, || {
                        count.fetch_add(1, Ordering::Relaxed);
                        available()
                    });
                    assert_eq!(result.version, Some(Version::new(1, 2, 3)));
                });
            }
        });
        assert_eq!(count.load(Ordering::Relaxed), 1);
    }
}
