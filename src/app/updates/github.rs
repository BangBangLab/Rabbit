//! GitHub supplies release metadata over HTTPS. Use only the fixed Rabbit
//! repository, stable tags, exact platform names and matching asset digests.
use super::{
    release::{Installer, Release, Source, file_name, stable},
    transport,
};
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use std::io::Read;

const API: &str = "https://api.github.com/repos/BangBangLab/Rabbit-Markdown/releases/latest";
pub(super) const RELEASES: &str = "https://github.com/BangBangLab/Rabbit-Markdown/releases";
#[derive(Deserialize)]
struct Payload {
    tag_name: String,
    html_url: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<Asset>,
}
#[derive(Deserialize)]
struct Asset {
    name: String,
    size: u64,
    state: String,
    digest: Option<String>,
    browser_download_url: String,
}

fn parse(data: impl Read, os: &str, arch: &str) -> Result<Release> {
    let info: Payload = transport::json(data)?;
    let version = info
        .tag_name
        .strip_prefix('v')
        .and_then(stable)
        .context(tr!("无效的正式版本号。"))?;
    ensure!(
        !info.draft && !info.prerelease && info.html_url == format!("{RELEASES}/tag/v{version}"),
        tr!("未找到 Rabbit 正式版。")
    );
    let installer = file_name(&version, os, arch).and_then(|name| {
        let mut assets = info.assets.iter().filter(|a| a.name == name);
        let asset = assets.next()?;
        let source = Source::GitHub;
        if assets.next().is_some()
            || asset.state != "uploaded"
            || asset.browser_download_url != source.asset_url(&version, &name)
        {
            return None;
        }
        let hash = asset.digest.as_deref()?.strip_prefix("sha256:")?;
        Installer::new(source, &version, name, asset.size, hash)
    });
    Ok(Release { version, installer })
}

pub(super) fn latest() -> Result<Release> {
    let mut response = transport::metadata(API, "application/vnd.github+json")?;
    parse(
        response.body_mut().as_reader(),
        std::env::consts::OS,
        std::env::consts::ARCH,
    )
}

#[cfg(test)]
mod tests;
