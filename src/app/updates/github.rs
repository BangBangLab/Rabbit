//! GitHub supplies release metadata over HTTPS. Use only the fixed Rabbit
//! repository, stable tags, exact platform names and matching asset digests.
use anyhow::{Context, Result, bail, ensure};
use semver::Version;
use serde::Deserialize;
use std::{io::Read, time::Duration};
use ureq::{Agent, Body, http::Response};
use url::Url;

const API: &str = "https://api.github.com/repos/BangBangLab/Rabbit/releases/latest";
pub(super) const RELEASES: &str = "https://github.com/BangBangLab/Rabbit/releases";
const MAX_JSON: u64 = 1024 * 1024;
const MAX_DOWNLOAD: u64 = 512 * 1024 * 1024;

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
    pub(super) url: String,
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

fn parse(data: impl Read, os: &str, arch: &str) -> Result<Release> {
    let mut body = vec![];
    data.take(MAX_JSON + 1)
        .read_to_end(&mut body)
        .context("无法读取 GitHub 的版本信息。")?;
    ensure!(body.len() as u64 <= MAX_JSON, "GitHub 的版本信息过大。");
    let info: Payload = serde_json::from_slice(&body).context("无法识别 GitHub 的版本信息。")?;
    let version = info
        .tag_name
        .strip_prefix('v')
        .and_then(stable)
        .context("无效的正式版本号。")?;
    ensure!(
        !info.draft && !info.prerelease && info.html_url == format!("{RELEASES}/tag/v{version}"),
        "未找到 Rabbit 正式版。"
    );
    let installer = file_name(&version, os, arch).and_then(|name| {
        let mut assets = info.assets.iter().filter(|a| a.name == name);
        let asset = assets.next()?;
        let url = format!("{RELEASES}/download/v{version}/{name}");
        if assets.next().is_some()
            || asset.state != "uploaded"
            || asset.browser_download_url != url
            || !(1..=MAX_DOWNLOAD).contains(&asset.size)
        {
            return None;
        }
        let hash = asset.digest.as_deref()?.strip_prefix("sha256:")?;
        if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let mut digest = [0; 32];
        for (i, value) in digest.iter_mut().enumerate() {
            *value = u8::from_str_radix(&hash[i * 2..i * 2 + 2], 16).ok()?;
        }
        Some(Installer {
            name,
            size: asset.size,
            digest,
            url,
        })
    });
    Ok(Release { version, installer })
}

fn agent(timeout: Duration) -> Agent {
    Agent::config_builder()
        .tls_config(crate::app::network::tls())
        .https_only(true)
        .user_agent("Rabbit-Markdown")
        .max_redirects(0)
        .http_status_as_error(false)
        .max_response_header_size(64 * 1024)
        .timeout_connect(Some(Duration::from_secs(8)))
        .timeout_resolve(Some(Duration::from_secs(5)))
        .timeout_per_read(Some(Duration::from_secs(20)))
        .timeout_global(Some(timeout))
        .build()
        .new_agent()
}

fn get(agent: &Agent, url: &str, accept: &str) -> Result<Response<Body>> {
    agent
        .get(url)
        .header("Accept", accept)
        .header("Accept-Encoding", "identity")
        .call()
        .map_err(|e| match e {
            ureq::Error::Timeout(_) => anyhow::anyhow!("连接 GitHub 超时，请稍后再试。"),
            ureq::Error::Tls(_) | ureq::Error::Rustls(_) => {
                anyhow::anyhow!("无法验证 GitHub 的安全连接。")
            }
            _ => anyhow::anyhow!("无法连接 GitHub，请检查网络后重试。"),
        })
}

pub(super) fn latest() -> Result<Release> {
    let mut response = get(
        &agent(Duration::from_secs(18)),
        API,
        "application/vnd.github+json",
    )?;
    match response.status().as_u16() {
        200 => parse(
            response.body_mut().as_reader(),
            std::env::consts::OS,
            std::env::consts::ARCH,
        ),
        403 | 429 => bail!("GitHub 暂时限制了访问，请稍后再试。"),
        status => bail!("GitHub 暂时无法提供最新版本（HTTP {status}）。"),
    }
}

fn allowed_redirect(raw: &str) -> bool {
    raw.len() <= 16 * 1024
        && Url::parse(raw).is_ok_and(|url| {
            url.scheme() == "https"
                && url.username().is_empty()
                && url.password().is_none()
                && url.port().is_none()
                && matches!(
                    url.host_str(),
                    Some("release-assets.githubusercontent.com" | "objects.githubusercontent.com")
                )
        })
}

impl Installer {
    pub fn open(&self) -> Result<Response<Body>> {
        let client = agent(Duration::from_secs(30 * 60));
        let mut url = self.url.clone();
        for _ in 0..=3 {
            let response = get(&client, &url, "application/octet-stream")?;
            let status = response.status().as_u16();
            if matches!(status, 301 | 302 | 303 | 307 | 308) {
                let next = response
                    .headers()
                    .get("Location")
                    .and_then(|v| v.to_str().ok())
                    .filter(|s| allowed_redirect(s))
                    .context("已阻止来自未知地址的安装包。")?;
                url = next.to_owned();
                continue;
            }
            ensure!(status == 200, "无法下载更新（HTTP {status}）。");
            if let Some(size) = response.headers().get("Content-Length") {
                ensure!(
                    size.to_str().ok().and_then(|s| s.parse::<u64>().ok()) == Some(self.size),
                    "安装包大小与发布页不符。"
                );
            }
            return Ok(response);
        }
        bail!("安装包重定向次数过多。")
    }
}

#[cfg(test)]
mod tests;
