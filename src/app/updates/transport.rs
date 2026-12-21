//! HTTPS transport shared by the release catalog and installer downloads.
//! Redirects are opt-in and constrained to the selected service's attachment hosts.
use super::release::{Installer, Source};
use anyhow::{Context, Result, bail, ensure};
use serde::de::DeserializeOwned;
use std::{io::Read, ops::Range, time::Duration};
use ureq::{
    Agent, Body,
    http::{HeaderMap, Response},
};
use url::Url;

const MAX_JSON: u64 = 1024 * 1024;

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

fn get(
    agent: &Agent,
    url: &str,
    accept: &str,
    range: Option<&Range<u64>>,
) -> Result<Response<Body>> {
    let mut request = agent
        .get(url)
        .header("Accept", accept)
        .header("Accept-Encoding", "identity");
    if let Some(range) = range {
        request = request.header("Range", format!("bytes={}-{}", range.start, range.end - 1));
    }
    request.call().map_err(|e| match e {
        ureq::Error::Timeout(_) => anyhow::anyhow!(tr!("连接超时，请稍后再试。")),
        ureq::Error::Tls(_) | ureq::Error::Rustls(_) => {
            anyhow::anyhow!(tr!("无法验证更新服务器的安全连接。"))
        }
        _ => anyhow::anyhow!(tr!("无法连接更新服务器，请检查网络后重试。")),
    })
}

pub(super) fn metadata(api: &str, accept: &str) -> Result<Response<Body>> {
    let response = get(&agent(Duration::from_secs(16)), api, accept, None)?;
    match response.status().as_u16() {
        200 => Ok(response),
        403 | 429 => bail!(tr!("检查过于频繁，请稍后再试。")),
        _ => bail!(tr!("暂时无法获取更新，请稍后重试。")),
    }
}

pub(super) fn json<T: DeserializeOwned>(data: impl Read) -> Result<T> {
    let mut body = vec![];
    data.take(MAX_JSON + 1)
        .read_to_end(&mut body)
        .context(tr!("无法读取版本信息。"))?;
    ensure!(body.len() as u64 <= MAX_JSON, tr!("版本信息过大。"));
    serde_json::from_slice(&body).context(tr!("无法识别版本信息。"))
}

fn allowed_redirect(source: Source, name: &str, raw: &str) -> bool {
    if raw.len() > 16 * 1024 {
        return false;
    }
    let Ok(url) = Url::parse(raw) else {
        return false;
    };
    if url.scheme() != "https"
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
        || url.fragment().is_some()
    {
        return false;
    }
    match (source, url.host_str()) {
        (
            Source::GitHub,
            Some("release-assets.githubusercontent.com" | "objects.githubusercontent.com"),
        ) => true,
        (Source::Gitee, Some("gitee.com")) => {
            let segments: Vec<_> = url.path().split('/').collect();
            matches!(segments.as_slice(), ["", "anbang_wang", repo, "attach_files", id, "download", file]
                if repo.eq_ignore_ascii_case("Rabbit") && numeric(id) && *file == name)
        }
        (Source::Gitee, Some("foruda.gitee.com")) => {
            // The storage host normalizes uploaded filenames (including
            // SHA256SUMS.txt) to lowercase. Keep the catalog and origin exact.
            let segments: Vec<_> = url.path().split('/').collect();
            matches!(segments.as_slice(), ["", "attach_file", id, file]
                if numeric(id) && (*file == name || *file == name.to_ascii_lowercase()))
        }
        _ => false,
    }
}

fn numeric(id: &str) -> bool {
    !id.is_empty() && id.bytes().all(|c| c.is_ascii_digit())
}

/// A 200 response to a Range request is the *entire* file. Never append it.
fn verify_headers(
    status: u16,
    headers: &HeaderMap,
    size: u64,
    requested: Option<Range<u64>>,
) -> Result<Option<Range<u64>>> {
    let range = match (status, requested) {
        (200, _) if !headers.contains_key("Content-Range") => None,
        (206, Some(span)) if span.start < span.end && span.end <= size => {
            let expected = format!("bytes {}-{}/{size}", span.start, span.end - 1);
            ensure!(
                headers.get("Content-Range").and_then(|v| v.to_str().ok()) == Some(&expected),
                tr!("续传位置不正确，请重试。")
            );
            Some(span)
        }
        _ => bail!(msg!("无法下载更新（HTTP {0}）。", status)),
    };
    let bytes = range.as_ref().map_or(size, |span| span.end - span.start);
    if let Some(length) = headers.get("Content-Length") {
        ensure!(
            length.to_str().ok().and_then(|s| s.parse::<u64>().ok()) == Some(bytes),
            tr!("文件大小与发布页不符。")
        );
    }
    if let Some(encoding) = headers.get("Content-Encoding") {
        ensure!(encoding == "identity", tr!("更新文件编码不正确。"));
    }
    if let Some(mime) = headers.get("Content-Type").and_then(|v| v.to_str().ok()) {
        ensure!(
            !mime.to_ascii_lowercase().contains("html"),
            tr!("更新文件无法直接下载。")
        );
    }
    Ok(range)
}

pub(super) struct Transfer {
    /// None indicates a whole-file 200 response, including ignored ranges.
    pub range: Option<Range<u64>>,
    pub reader: Box<dyn Read>,
}

fn attachment(
    client: &Agent,
    source: Source,
    url: &str,
    name: &str,
    size: u64,
    mut range: Option<Range<u64>>,
) -> Result<Transfer> {
    if let Some(span) = &range {
        ensure!(
            span.start < span.end && span.end <= size,
            tr!("下载范围无效。")
        );
    }
    let mut url = url.to_owned();
    for _ in 0..=3 {
        let mut response = get(client, &url, "application/octet-stream", range.as_ref())?;
        if matches!(response.status().as_u16(), 400 | 416 | 501)
            && range.as_ref() == Some(&(0..size))
        {
            // Some mirrors reject ranges instead of ignoring them. This is
            // safe for the initial request only, never for a worker's part.
            range = None;
            response = get(client, &url, "application/octet-stream", None)?;
        }
        let status = response.status().as_u16();
        if matches!(status, 301 | 302 | 303 | 307 | 308) {
            let next = response
                .headers()
                .get("Location")
                .and_then(|v| v.to_str().ok())
                .filter(|s| allowed_redirect(source, name, s))
                .context(tr!("已阻止来自未知地址的更新。"))?;
            url = next.to_owned();
            continue;
        }
        let range = verify_headers(status, response.headers(), size, range)?;
        return Ok(Transfer {
            range,
            reader: Box::new(response.into_body().into_reader()),
        });
    }
    bail!(tr!("文件重定向次数过多。"))
}

pub(super) fn checksum(url: &str, name: &str, size: u64) -> Result<Box<dyn Read>> {
    Ok(attachment(
        &agent(Duration::from_secs(20)),
        Source::Gitee,
        url,
        name,
        size,
        None,
    )?
    .reader)
}

/// Pool connections for this download only. The first request spans the
/// whole installer. Its actual status (206 or 200) determines how we read it.
pub(super) fn downloads() -> impl Fn(&Installer, Range<u64>) -> Result<Transfer> + Sync {
    let client = agent(Duration::from_secs(30 * 60));
    move |file, span| {
        attachment(
            &client,
            file.source,
            &file.url,
            &file.name,
            file.size,
            Some(span),
        )
    }
}

#[cfg(test)]
mod tests;
