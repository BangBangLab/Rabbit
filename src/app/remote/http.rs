//! Anonymous image requests. Validate every redirect, filter the actual
//! direct socket addresses and limit proxy use to fixed HTTPS media hosts.
#[cfg(test)]
mod tests;

use anyhow::{Context, Result, bail, ensure};
use std::{
    io::{self, Read},
    net::IpAddr,
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};
use ureq::{
    Agent, Error, Proxy,
    config::Config,
    http::Uri,
    unversioned::{
        resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver},
        transport::{DefaultConnector, NextTimeout},
    },
};
use url::{Host, Url};

const MAX_BYTES: usize = 16 * 1024 * 1024;
const TOTAL: Duration = Duration::from_secs(20);
const REDIRECTS: usize = 4;
const PRIVATE: &str = "为保护隐私，不能请求本机、内网或保留地址。";

pub(in crate::app) fn is_web(raw: &str) -> bool {
    raw.get(..7)
        .is_some_and(|s| s.eq_ignore_ascii_case("http://"))
        || raw
            .get(..8)
            .is_some_and(|s| s.eq_ignore_ascii_case("https://"))
}

fn public_address(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => !matches!(
            v4.octets(),
            [0 | 10 | 127 | 224..=255, ..]
                | [100, 64..=127, ..]
                | [169, 254, ..]
                | [172, 16..=31, ..]
                | [192, 168, ..]
                | [192, 0, 0 | 2, _]
                | [192, 88, 99, _]
                | [198, 18 | 19, ..]
                | [198, 51, 100, _]
                | [203, 0, 113, _]
        ),
        IpAddr::V6(v6) => {
            // Only global unicast. Exclude protocol assignments, transition
            // mechanisms and the documentation prefixes within 2000::/3.
            let [a, b, ..] = v6.segments();
            (0x2000..0x4000).contains(&a)
                && !matches!(
                    (a, b),
                    (0x2001, 0..=0x1ff | 0xdb8) | (0x2002, _) | (0x3fff, 0..=0xfff)
                )
        }
    }
}

#[derive(Debug, Default)]
struct PublicDns(DefaultResolver);
impl Resolver for PublicDns {
    fn resolve(
        &self,
        uri: &Uri,
        config: &Config,
        timeout: NextTimeout,
    ) -> Result<ResolvedSocketAddrs, Error> {
        let addresses = self.0.resolve(uri, config, timeout)?;
        if addresses.iter().any(|addr| !public_address(addr.ip())) {
            return Err(Error::Io(io::Error::new(
                io::ErrorKind::PermissionDenied,
                tr!(PRIVATE),
            )));
        }
        Ok(addresses)
    }
}

fn checked(mut url: Url) -> Result<Url> {
    ensure!(
        is_web(url.as_str()) && url.as_str().len() <= 8192,
        tr!("图片地址无效或过长。")
    );
    ensure!(
        url.username().is_empty() && url.password().is_none(),
        tr!("请使用不带用户名或密码的图片地址。")
    );
    ensure!(
        url.port().is_none(),
        tr!("远程图片只支持标准 HTTP 和 HTTPS 端口。")
    );
    let public = match url.host() {
        Some(Host::Domain(name)) => {
            let name = name.trim_end_matches('.');
            name.contains('.')
                && !name.split('.').any(str::is_empty)
                && ![
                    ".localhost",
                    ".local",
                    ".localdomain",
                    ".internal",
                    ".home.arpa",
                    ".lan",
                    ".onion",
                ]
                .iter()
                .any(|suffix| name.ends_with(suffix))
        }
        Some(Host::Ipv4(ip)) => public_address(ip.into()),
        Some(Host::Ipv6(ip)) => public_address(ip.into()),
        None => false,
    };
    ensure!(public, tr!(PRIVATE));
    url.set_fragment(None);
    Ok(url)
}

pub(super) fn parse(raw: &str) -> Result<Url> {
    ensure!(
        raw.len() <= 8192
            && is_web(raw)
            && !raw.contains('\\')
            && !raw.chars().any(char::is_control),
        tr!("图片地址无效或过长。")
    );
    checked(Url::parse(raw).context(tr!("图片地址无效。"))?)
}

fn redirect(url: &Url, location: &str) -> Result<Url> {
    let next = checked(url.join(location).context(tr!("图片重定向地址无效。"))?)?;
    ensure!(
        url.scheme() != "https" || next.scheme() == "https",
        tr!("图片网站尝试降级为不安全的 HTTP 连接。")
    );
    Ok(next)
}

pub(super) struct Client {
    direct: Agent,
    github: Option<Agent>,
}

pub(super) fn client() -> Client {
    with_resolver(PublicDns::default(), Proxy::try_from_env())
}

// A proxy resolves hostnames itself, so never send arbitrary document URLs
// through it. These fixed public HTTPS origins are common in GitHub README
// files. Every redirect is routed afresh. No proxy credentials are supplied.
fn github_media(url: &Url) -> bool {
    url.scheme() == "https"
        && matches!(
            url.host_str(),
            Some(
                "github.com"
                    | "raw.githubusercontent.com"
                    | "media.githubusercontent.com"
                    | "avatars.githubusercontent.com"
                    | "user-images.githubusercontent.com"
                    | "private-user-images.githubusercontent.com"
                    | "camo.githubusercontent.com"
                    | "github.githubassets.com"
            )
        )
}

impl Client {
    fn agent(&self, url: &Url) -> &Agent {
        if github_media(url)
            && let Some(agent) = &self.github
            && let Some(proxy) = agent.config().proxy()
            && let Ok(uri) = url.as_str().parse::<Uri>()
            && !proxy.is_no_proxy(&uri)
        {
            return agent;
        }
        &self.direct
    }
}

fn with_resolver(resolver: impl Resolver, proxy: Option<Proxy>) -> Client {
    let direct = Agent::with_parts(config(None), DefaultConnector::default(), resolver);
    let github = proxy
        .filter(|p| {
            p.username().is_none()
                && p.password().is_none()
                && matches!(
                    p.protocol(),
                    ureq::ProxyProtocol::Http | ureq::ProxyProtocol::Https
                )
        })
        .map(|p| config(Some(p)).new_agent());
    Client { direct, github }
}

fn config(proxy: Option<Proxy>) -> Config {
    Agent::config_builder()
        .tls_config(crate::app::network::tls())
        .proxy(proxy)
        .user_agent("Rabbit Markdown")
        .max_redirects(0)
        .http_status_as_error(false)
        .max_response_header_size(32 * 1024)
        .timeout_connect(Some(Duration::from_secs(5)))
        .timeout_resolve(Some(Duration::from_secs(4)))
        .timeout_per_read(Some(Duration::from_secs(6)))
        .timeout_global(Some(TOTAL))
        .build()
}

// Do not expose query strings, access tokens or verbose transport diagnostics.
fn friendly(error: Error) -> anyhow::Error {
    anyhow::anyhow!(match error {
        Error::Timeout(_) => tr!("图片加载超时，请稍后重试。"),
        Error::Io(e) if e.kind() == io::ErrorKind::PermissionDenied => tr!(PRIVATE),
        Error::Tls(_) | Error::Rustls(_) => tr!("无法验证图片网站的安全连接。"),
        _ => tr!("无法连接图片网站，请检查网络或图片地址。"),
    })
}

pub(super) fn fetch(client: &Client, raw: &str, cancelled: &AtomicBool) -> Result<Vec<u8>> {
    let mut url = parse(raw)?;
    let start = Instant::now();
    for _ in 0..=REDIRECTS {
        ensure!(!cancelled.load(Ordering::Relaxed), tr!("已停止加载。"));
        let left = TOTAL
            .checked_sub(start.elapsed())
            .context(tr!("图片加载超时。"))?;
        let mut response = client
            .agent(&url)
            .get(url.as_str())
            .header(
                "Accept",
                "image/png,image/jpeg,image/webp,image/gif,image/svg+xml,image/bmp",
            )
            .config()
            .timeout_global(Some(left))
            .build()
            .call()
            .map_err(friendly)?;
        let status = response.status().as_u16();
        if matches!(status, 301 | 302 | 303 | 307 | 308) {
            let location = response
                .headers()
                .get("location")
                .and_then(|v| v.to_str().ok())
                .context(tr!("图片网站没有提供新地址。"))?;
            url = redirect(&url, location)?;
            continue;
        }
        ensure!(status == 200, msg!("图片网站返回 HTTP {0}。", status));
        if let Some(content_type) = response.headers().get("content-type") {
            let mime = content_type
                .to_str()
                .unwrap_or_default()
                .split(';')
                .next()
                .unwrap_or_default()
                .trim()
                .to_ascii_lowercase();
            ensure!(
                mime.starts_with("image/") || mime == "application/octet-stream",
                tr!("链接未返回图片，请检查是否需要登录。")
            );
        }
        if let Some(n) = response
            .headers()
            .get("content-length")
            .and_then(|h| h.to_str().ok())
            .and_then(|s| s.parse::<u64>().ok())
        {
            ensure!(n <= MAX_BYTES as u64, tr!("远程图片超过 16 MiB。"));
        }
        return read_body(response.body_mut().as_reader(), cancelled, start);
    }
    bail!(tr!("图片重定向次数过多。"))
}

fn read_body(mut reader: impl Read, cancelled: &AtomicBool, start: Instant) -> Result<Vec<u8>> {
    let mut data = Vec::new();
    let mut buf = [0; 32 * 1024];
    loop {
        ensure!(!cancelled.load(Ordering::Relaxed), tr!("已停止加载。"));
        ensure!(start.elapsed() < TOTAL, tr!("图片加载超时。"));
        let len = reader
            .read(&mut buf)
            .context(tr!("图片下载中断，请重试。"))?;
        if len == 0 {
            ensure!(!data.is_empty(), tr!("图片文件为空。"));
            return Ok(data);
        }
        ensure!(data.len() + len <= MAX_BYTES, tr!("远程图片超过 16 MiB。"));
        data.extend_from_slice(&buf[..len]);
    }
}
