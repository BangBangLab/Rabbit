use super::*;

#[test]
fn redirects_are_limited_to_each_services_attachment_paths() {
    let github = |url| allowed_redirect(Source::GitHub, "Rabbit.msi", url);
    let gitee = |url| allowed_redirect(Source::Gitee, "Rabbit.msi", url);
    for raw in [
        "https://release-assets.githubusercontent.com/assets/x?sig=test",
        "https://objects.githubusercontent.com/path",
    ] {
        assert!(github(raw));
        assert!(!gitee(raw));
    }
    for raw in [
        "https://gitee.com/anbang_wang/Rabbit/attach_files/3978790/download/Rabbit.msi",
        "https://gitee.com/anbang_wang/rabbit/attach_files/3978790/download/Rabbit.msi",
        "https://foruda.gitee.com/attach_file/1796378559986311311/Rabbit.msi?download=1",
    ] {
        assert!(gitee(raw));
        assert!(!github(raw));
    }
    for raw in [
        "http://objects.githubusercontent.com/path",
        "https://objects.githubusercontent.com.evil.example/path",
        "https://objects.githubusercontent.com:1234/path",
        "https://user@objects.githubusercontent.com/path",
        "file:///installer",
        "https://unknown.example/path",
        "https://gitee.com/login",
        "https://gitee.com/somebody/Rabbit/attach_files/12/download/Rabbit.msi",
        "https://gitee.com/anbang_wang/project/attach_files/12/download/Rabbit.msi",
        "https://foruda.gitee.com/attach_file/12/other.msi",
        "https://foruda.gitee.com.evil.example/attach_file/12/Rabbit.msi",
        "https://foruda.gitee.com/attach_file/abc/Rabbit.msi",
        "https://user@foruda.gitee.com/attach_file/12/Rabbit.msi",
    ] {
        assert!(!github(raw) && !gitee(raw));
    }
}

#[test]
fn gitee_cdn_lowercases_the_installer_and_manifest_only_on_the_final_hop() {
    for name in [
        "Rabbit-1.0.3-windows-amd64.msi",
        "Rabbit-1.0.3-macos-arm64.pkg",
        "Rabbit-1.0.3-linux-x86.deb",
        "SHA256SUMS.txt",
    ] {
        let lower = name.to_ascii_lowercase();
        let attachment = "https://gitee.com/anbang_wang/Rabbit/attach_files/4254280/download";
        let cdn = "https://foruda.gitee.com/attach_file/1797778248433660572";
        let allowed = |url: String| allowed_redirect(Source::Gitee, name, &url);
        assert!(allowed(format!("{attachment}/{name}")));
        assert!(!allowed(format!("{attachment}/{lower}")));
        assert!(allowed(format!("{cdn}/{name}")));
        assert!(allowed(format!("{cdn}/{lower}?download=1")));
        assert!(!allowed(format!("{cdn}/{}", name.to_ascii_uppercase())));
        assert!(!allowed(format!("{cdn}/{lower}.zip")));
        assert!(!allowed(format!("{cdn}/other/{lower}")));
        assert!(!allowed(format!("{cdn}/{lower}#extra")));
    }
    let name = "Rabbit-1.0.3-windows-amd64.msi";
    for wrong in [
        "rabbit-1.0.4-windows-amd64.msi",
        "rabbit-1.0.3-windows-arm64.msi",
        "rabbit-1.0.3-windows-amd64.mSI",
    ] {
        let url = format!("https://foruda.gitee.com/attach_file/123/{wrong}");
        assert!(!allowed_redirect(Source::Gitee, name, &url));
    }
}

#[test]
fn ranges_have_to_match_the_requested_offset_and_total() {
    let mut h = HeaderMap::new();
    h.insert("Content-Length", "1000".parse().unwrap());
    assert_eq!(verify_headers(200, &h, 1000, None).unwrap(), None);
    assert_eq!(verify_headers(200, &h, 1000, Some(25..1000)).unwrap(), None);
    h.insert("Content-Type", "text/html; charset=utf-8".parse().unwrap());
    assert!(verify_headers(200, &h, 1000, None).is_err());
    h.remove("Content-Type");
    assert!(verify_headers(206, &h, 1000, Some(25..1000)).is_err());
    h.insert("Content-Range", "bytes 25-999/1000".parse().unwrap());
    assert!(verify_headers(206, &h, 1000, Some(25..1000)).is_err());
    h.insert("Content-Length", "975".parse().unwrap());
    assert_eq!(
        verify_headers(206, &h, 1000, Some(25..1000)).unwrap(),
        Some(25..1000)
    );
    assert!(verify_headers(200, &h, 1000, Some(25..1000)).is_err());
    assert!(verify_headers(206, &h, 1000, None).is_err());
    for wrong in [
        "bytes 24-999/1000",
        "bytes 25-998/1000",
        "bytes 25-999/1100",
        "bytes 25-999/*",
    ] {
        h.insert("Content-Range", wrong.parse().unwrap());
        assert!(verify_headers(206, &h, 1000, Some(25..1000)).is_err());
    }
}

#[test]
fn whole_range_and_bounded_parts_must_match_exactly() {
    let mut h = HeaderMap::new();
    h.insert("Content-Range", "bytes 0-999/1000".parse().unwrap());
    assert_eq!(
        verify_headers(206, &h, 1000, Some(0..1000)).unwrap(),
        Some(0..1000)
    );
    h.insert("Content-Range", "bytes 50-99/1000".parse().unwrap());
    h.insert("Content-Length", "50".parse().unwrap());
    assert_eq!(
        verify_headers(206, &h, 1000, Some(50..100)).unwrap(),
        Some(50..100)
    );
    for span in [0..100, 50..101, 50..50, 50..1001, 49..100] {
        assert!(verify_headers(206, &h, 1000, Some(span)).is_err());
    }
    h.insert("Content-Encoding", "gzip".parse().unwrap());
    assert!(verify_headers(206, &h, 1000, Some(50..100)).is_err());
}
