//! Shared stable-release rules. A cached version is only a hint, never a URL
//! or an installer digest. Resolve both again when the user chooses Download.
use super::{current, gitee, github};
use anyhow::{Result, ensure};
use semver::Version;

pub(super) const MAX_DOWNLOAD: u64 = 512 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Source {
    Gitee,
    GitHub,
}

impl Source {
    pub fn releases(self) -> &'static str {
        match self {
            Self::GitHub => github::RELEASES,
            Self::Gitee => gitee::RELEASES,
        }
    }

    pub fn asset_url(self, version: &Version, file: &str) -> String {
        format!("{}/download/v{version}/{file}", self.releases())
    }
}

#[derive(Clone, Debug)]
pub(super) struct Release {
    pub version: Version,
    pub installer: Option<Installer>,
}

#[derive(Clone, Debug)]
pub(super) struct Installer {
    pub name: String,
    pub size: u64,
    pub digest: [u8; 32],
    pub source: Source,
    pub url: String,
}

impl Installer {
    pub fn new(
        source: Source,
        version: &Version,
        name: String,
        size: u64,
        hash: &str,
    ) -> Option<Self> {
        if !(1..=MAX_DOWNLOAD).contains(&size)
            || hash.len() != 64
            || !hash.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return None;
        }
        let mut digest = [0; 32];
        for (i, value) in digest.iter_mut().enumerate() {
            *value = u8::from_str_radix(&hash[i * 2..i * 2 + 2], 16).ok()?;
        }
        Some(Self {
            url: source.asset_url(version, &name),
            source,
            name,
            size,
            digest,
        })
    }
}

pub(super) fn stable(raw: &str) -> Option<Version> {
    let version = Version::parse(raw).ok()?;
    (version.pre.is_empty() && version.build.is_empty()).then_some(version)
}

pub(super) fn file_name(version: &Version, os: &str, arch: &str) -> Option<String> {
    let arch = match arch {
        "x86_64" => "amd64",
        "aarch64" => "arm64",
        "x86" if os != "macos" => "x86",
        _ => return None,
    };
    let ext = match os {
        "windows" => "msi",
        "macos" => "pkg",
        "linux" => "deb",
        _ => return None,
    };
    Some(format!("Rabbit-{version}-{os}-{arch}.{ext}"))
}

pub(super) fn latest(check_primary: bool, known: Option<&Version>) -> Result<Version> {
    discover(check_primary, known, gitee::latest, || {
        Ok(github::latest()?.version)
    })
}

fn discover(
    check_primary: bool,
    known: Option<&Version>,
    mirror: impl FnOnce() -> Result<Version>,
    primary: impl FnOnce() -> Result<Version>,
) -> Result<Version> {
    let Ok(version) = mirror() else {
        return primary();
    };
    let stale = version < current() || known.is_some_and(|cached| cached > &version);
    if check_primary || stale {
        match primary() {
            Ok(newest) => return Ok(newest),
            Err(e) if stale => return Err(e),
            Err(_) => {}
        }
    }
    Ok(version)
}

pub(super) fn installer(source: Source, expected: &Version) -> Result<Installer> {
    let release = match source {
        Source::Gitee => gitee::release(expected)?,
        Source::GitHub => github::latest()?,
    };
    ensure!(
        release.version == *expected && *expected > current(),
        tr!("版本已变化，请重新检查更新。")
    );
    release
        .installer
        .ok_or_else(|| anyhow::anyhow!(tr!("未找到适合此设备的安装包，请查看发行说明。")))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn use_gitee_first_and_check_the_primary_if_stale_forced_or_unavailable() {
        let one = Version::new(current().major + 1, 0, 0);
        let two = Version::new(one.major, 0, 1);
        let mirror = || Ok(one.clone());
        let primary = || Ok(two.clone());
        let offline = || anyhow::bail!("offline");
        assert_eq!(
            discover(false, None, mirror, || panic!("unexpected GitHub request")).unwrap(),
            one
        );
        assert_eq!(discover(true, None, mirror, primary).unwrap(), two);
        assert_eq!(discover(false, Some(&two), mirror, primary).unwrap(), two);
        assert_eq!(discover(false, None, offline, primary).unwrap(), two);
        assert_eq!(discover(true, None, mirror, offline).unwrap(), one);
        assert!(discover(false, Some(&two), mirror, offline).is_err());
        assert!(discover(false, None, offline, offline).is_err());
    }
}
