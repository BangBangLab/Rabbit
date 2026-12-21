use super::*;
use std::{
    io::{BufRead, BufReader, Write},
    net::{SocketAddr, TcpListener},
};

#[test]
fn only_public_web_images_and_standard_ports() {
    for raw in [
        "file:///etc/hosts",
        "//example.org/x",
        "ftp://example.org/a",
        "https://example.org:8080/",
        "http://localhost",
        "http://x.localhost./",
        "https://one.lan",
        "http://printer",
        "http://10.0.0.4",
        "http://172.16.5.2",
        "http://192.168.0.4",
        "https://169.254.1.3/",
        "http://127.1/",
        "http://0x7f000001/",
        "http://[::1]",
        "https://[::ffff:127.0.0.1]/",
        "https://[fd00::4]",
        "https://[2001:db8::1]/",
        "https://[ff02::1]/",
        "http://100.64.3.7/",
        "https://a:b@example.org/x",
        "https://example.org/x\n",
        "https://example.org\\x",
    ] {
        assert!(parse(raw).is_err(), "{raw}");
    }
    let url = parse("HTTPS://例子.测试:443/图.png?a=1#fragment").unwrap();
    assert_eq!(
        url.as_str(),
        "https://xn--fsqu00a.xn--0zwm56d/%E5%9B%BE.png?a=1"
    );
    assert!(parse("http://8.8.8.8:80/").is_ok());
    assert!(parse("https://[2606:4700:4700::1111]/").is_ok());
    assert!(parse(&format!("https://example.org/{}", "a".repeat(8192))).is_err());
    assert!(redirect(&url, "http://images.example.org/x").is_err());
    assert!(redirect(&url, "//127.0.0.1/x").is_err());
    assert!(redirect(&url, "//user:pass@example.org/x").is_err());
    assert!(redirect(&url, "data:image/png,abc").is_err());
    assert!(redirect(&url, "../figure.png").is_ok());
}

#[test]
fn real_resolver_checks_the_returned_socket_addresses() {
    let err = client().direct.get("http://127.0.0.1/").call().unwrap_err();
    assert_eq!(friendly(err).to_string(), PRIVATE);
}

#[test]
fn body_limit_applies_after_decompression_and_cancel_interrupts_reads() {
    let stop = AtomicBool::new(false);
    let stream = io::repeat(0).take(MAX_BYTES as u64 + 1);
    assert!(
        read_body(stream, &stop, Instant::now())
            .unwrap_err()
            .to_string()
            .contains("16 MiB")
    );
    assert!(read_body(io::empty(), &stop, Instant::now()).is_err());
    assert!(read_body(io::repeat(0), &stop, Instant::now() - TOTAL).is_err());
    stop.store(true, Ordering::Release);
    assert!(
        read_body(io::repeat(0), &stop, Instant::now())
            .unwrap_err()
            .to_string()
            .contains("停止")
    );
}

// A test-only resolver directs the HTTP transport to a disposable loopback
// listener. The production connector never receives a loopback address.
#[derive(Debug)]
struct Fixture(SocketAddr);
impl Resolver for Fixture {
    fn resolve(&self, uri: &Uri, _: &Config, _: NextTimeout) -> Result<ResolvedSocketAddrs, Error> {
        assert_eq!(uri.host(), Some("images.example.org"));
        let mut addrs = self.empty();
        addrs.push(self.0);
        Ok(addrs)
    }
}
fn request(responses: &[&str]) -> (Result<Vec<u8>>, Vec<String>) {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    listener.set_nonblocking(true).unwrap();
    let agent = with_resolver(Fixture(listener.local_addr().unwrap()), None);
    std::thread::scope(|scope| {
        let server = scope.spawn(move || {
            let start = Instant::now();
            let mut requests = vec![];
            for response in responses {
                let mut socket = loop {
                    match listener.accept() {
                        Ok((socket, _)) => break socket,
                        Err(e)
                            if e.kind() == io::ErrorKind::WouldBlock
                                && start.elapsed().as_secs() < 6 =>
                        {
                            std::thread::sleep(Duration::from_millis(1));
                        }
                        Err(e) => panic!("HTTP fixture: {e}"),
                    }
                };
                socket.set_nonblocking(false).unwrap();
                socket
                    .set_read_timeout(Some(Duration::from_secs(3)))
                    .unwrap();
                let mut reader = BufReader::new(&socket);
                let mut headers = String::new();
                while !headers.ends_with("\r\n\r\n") {
                    assert!(reader.read_line(&mut headers).unwrap() > 0);
                }
                requests.push(headers);
                write!(socket, "HTTP/1.1 {response}").unwrap();
            }
            requests
        });
        let result = fetch(
            &agent,
            "http://images.example.org/d/figure?token=private#x",
            &AtomicBool::new(false),
        );
        (result, server.join().unwrap())
    })
}

#[test]
fn anonymous_get_keeps_queries_but_drops_fragments_cookies_and_referrers() {
    let (data, requests) = request(&[
        "302 Found\r\nLocation: ../final\r\nContent-Length: 0\r\nSet-Cookie: abc=123\r\nConnection: close\r\n\r\n",
        "200 OK\r\nContent-Type: image/svg+xml; charset=utf-8\r\nConnection: close\r\nContent-Length: 6\r\n\r\n<svg/>",
    ]);
    assert_eq!(data.unwrap(), b"<svg/>");
    assert!(requests[0].starts_with("GET /d/figure?token=private HTTP/1.1\r\n"));
    assert!(requests[1].starts_with("GET /final HTTP/1.1\r\n"));
    for headers in requests {
        let lower = headers.to_ascii_lowercase();
        assert!(
            !lower.contains("referer:")
                && !lower.contains("cookie:")
                && !lower.contains("authorization:")
        );
    }
}

#[test]
fn invalid_responses_do_not_leak_signed_queries() {
    for (response, expected) in [
        (
            "200 OK\r\nContent-Type: text/html\r\nContent-Length: 5\r\n\r\nlogin",
            "未返回图片",
        ),
        ("200 OK\r\nContent-Length: 16777217\r\n\r\n", "16 MiB"),
        ("403 Forbidden\r\nContent-Length: 0\r\n\r\n", "403"),
        (
            "302 Found\r\nContent-Length: 0\r\nLocation: http://localhost/p\r\n\r\n",
            "内网",
        ),
    ] {
        let err = request(&[response]).0.unwrap_err().to_string();
        assert!(!err.contains("private") && err.contains(expected), "{err}");
    }
    let response = "301 Moved\r\nLocation: /next\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
    let message = request(&[response; REDIRECTS + 1])
        .0
        .unwrap_err()
        .to_string();
    assert!(message.contains("次数过多"), "{message}");
}

#[test]
fn only_fixed_github_https_media_hosts_use_an_anonymous_proxy() {
    let proxy = Proxy::new("http://127.0.0.1:7890").unwrap();
    let c = with_resolver(PublicDns::default(), Some(proxy));
    let github = parse("https://raw.githubusercontent.com/repo/example.png").unwrap();
    assert!(c.agent(&github).config().proxy().is_some());
    for raw in [
        "http://raw.githubusercontent.com/x",
        "https://github.com.example.org/f",
        "https://images.example.org/f",
    ] {
        assert!(c.agent(&parse(raw).unwrap()).config().proxy().is_none());
    }
    let next = redirect(&github, "https://other.example.org/image").unwrap();
    assert!(c.agent(&next).config().proxy().is_none());
    let excluded = Proxy::builder(ureq::ProxyProtocol::Http)
        .host("127.0.0.1")
        .port(7890)
        .no_proxy("raw.githubusercontent.com")
        .build()
        .unwrap();
    let c = with_resolver(PublicDns::default(), Some(excluded));
    assert!(c.agent(&github).config().proxy().is_none());
    let private = Proxy::new("http://user:password@127.0.0.1:7890").unwrap();
    let c = with_resolver(PublicDns::default(), Some(private));
    assert!(c.agent(&github).config().proxy().is_none());
}

#[test]
#[ignore = "live HTTPS redirect smoke check"]
fn live_https_redirect_to_png() {
    let data = fetch(
        &client(),
        "https://www.rust-lang.org/logos/rust-logo-64x64.png",
        &AtomicBool::new(false),
    )
    .unwrap();
    let image = rabbit_markdown::media::decode_picture(&data).unwrap();
    assert_eq!((image.width, image.height), (64, 64));
}

#[test]
#[ignore = "explicit HTTPS smoke check against the project's public example"]
fn public_example_matches_the_bundled_png_over_https() {
    let bytes = fetch(&client(),
        "https://raw.githubusercontent.com/BangBangLab/Rabbit-Markdown/4ee107db6da09012f3f93f5784efb7d5df3a7f32/docs/examples/rabbit-assets/figure-001.png",
        &AtomicBool::new(false)).unwrap();
    assert!(bytes == include_bytes!("../../../../docs/examples/rabbit-assets/figure-001.png"));
}
