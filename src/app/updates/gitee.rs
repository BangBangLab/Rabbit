//! Gitee's release JSON lists links, but no SHA-256 digests. The mirror
//! carries the same SHA256SUMS.txt published by the upstream GitHub build.
use super::{
    release::{Installer, Release, Source, file_name, stable},
    transport,
};
use anyhow::{Context, Result, ensure};
use semver::Version;
use serde::Deserialize;
use std::{
    env::consts::{ARCH, OS},
    io::Read,
};

const API: &str = "https://gitee.com/api/v5/repos/anbang_wang/Rabbit/releases";
pub(super) const RELEASES: &str = "https://gitee.com/anbang_wang/Rabbit/releases";
const PUBLISHER_ID: u64 = 14728392;
const SUMS: &str = "SHA256SUMS.txt";
const MAX_SUMS: u64 = 64 * 1024;

#[derive(Deserialize)]
struct Publisher {
    id: u64,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
    size: Option<u64>,
}

#[derive(Deserialize)]
struct Metadata {
    id: u64,
    author: Publisher,
    tag_name: String,
    prerelease: bool,
    assets: Vec<Asset>,
}

struct Catalog {
    id: u64,
    version: Version,
    name: String,
}

fn asset<'a>(files: &'a [Asset], version: &Version, name: &str) -> Result<&'a Asset> {
    let mut matching = files.iter().filter(|f| f.name == name);
    let item = matching.next().context(tr!("更新文件尚未就绪。"))?;
    let canonical = Source::Gitee.asset_url(version, name);
    // The Gitee web UI may normalize the repository slug to lowercase.
    ensure!(
        matching.next().is_none()
            && (item.browser_download_url == canonical
                || item.browser_download_url == canonical.replacen("/Rabbit/", "/rabbit/", 1)),
        tr!("更新链接不匹配。")
    );
    Ok(item)
}

fn parse(data: impl Read, os: &str, arch: &str) -> Result<Catalog> {
    let info: Metadata = transport::json(data)?;
    let version = info
        .tag_name
        .strip_prefix('v')
        .and_then(stable)
        .context(tr!("无效的正式版本号。"))?;
    ensure!(
        info.id != 0 && !info.prerelease && info.author.id == PUBLISHER_ID,
        tr!("未找到 Rabbit 正式版。")
    );
    let name = file_name(&version, os, arch).context(tr!("请从发行说明选择安装包。"))?;
    // Do not advertise a partially uploaded mirror.
    asset(&info.assets, &version, &name)?;
    asset(&info.assets, &version, SUMS)?;
    Ok(Catalog {
        id: info.id,
        version,
        name,
    })
}

fn catalog() -> Result<Catalog> {
    let mut response = transport::metadata(&format!("{API}/latest"), "application/json")?;
    parse(response.body_mut().as_reader(), OS, ARCH)
}

pub(super) fn latest() -> Result<Version> {
    Ok(catalog()?.version)
}

fn digest<'a>(contents: &'a str, name: &str) -> Result<&'a str> {
    let mut matches = contents
        .trim_start_matches('\u{feff}')
        .lines()
        .filter_map(|line| line.split_once("  "))
        .filter_map(|(hash, file)| (file == name).then_some(hash));
    let hash = matches.next().context(tr!("缺少安装包校验信息。"))?;
    ensure!(matches.next().is_none(), tr!("安装包校验信息重复。"));
    Ok(hash)
}

impl Catalog {
    fn resolve(
        &self,
        files: &[Asset],
        sums: impl FnOnce(u64) -> Result<Box<dyn Read>>,
    ) -> Result<Installer> {
        let size = asset(files, &self.version, &self.name)?
            .size
            .context(tr!("缺少安装包大小。"))?;
        let length = asset(files, &self.version, SUMS)?
            .size
            .context(tr!("缺少校验文件大小。"))?;
        ensure!(
            (1..=MAX_SUMS).contains(&length),
            tr!("无效的校验文件大小。")
        );
        let mut contents = String::new();
        sums(length)?
            .take(length + 1)
            .read_to_string(&mut contents)
            .context(tr!("无法读取安装包校验信息。"))?;
        ensure!(contents.len() as u64 == length, tr!("校验文件不完整。"));
        Installer::new(
            Source::Gitee,
            &self.version,
            self.name.clone(),
            size,
            digest(&contents, &self.name)?,
        )
        .context(tr!("无效的安装包校验信息。"))
    }
}

pub(super) fn release(expected: &Version) -> Result<Release> {
    let data = catalog()?;
    ensure!(
        &data.version == expected,
        tr!("版本已变化，请重新检查更新。")
    );
    let endpoint = format!("{API}/{}/attach_files?per_page=100", data.id);
    let mut response = transport::metadata(&endpoint, "application/json")?;
    let files: Vec<Asset> = transport::json(response.body_mut().as_reader())?;
    let installer = data.resolve(&files, |length| {
        let url = Source::Gitee.asset_url(&data.version, SUMS);
        transport::checksum(&url, SUMS, length)
    })?;
    Ok(Release {
        version: data.version,
        installer: Some(installer),
    })
}

#[cfg(test)]
mod tests;
