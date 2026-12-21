use super::*;
use crate::app::updates::release::MAX_DOWNLOAD;
use semver::Version;
use serde_json::json;

fn fixture() -> serde_json::Value {
    let name = "Rabbit-1.12.0-windows-amd64.msi";
    json!({
        "tag_name": "v1.12.0", "html_url":format!("{RELEASES}/tag/v1.12.0"),
        "draft":false, "prerelease":false,
        "assets":[{"name":name, "size":127, "state":"uploaded",
            "browser_download_url":format!("{RELEASES}/download/v1.12.0/{name}"),
            "digest":format!("sha256:{}", "af".repeat(32))
        }]
    })
}
fn decode(input: &serde_json::Value) -> Result<Release> {
    parse(input.to_string().as_bytes(), "windows", "x86_64")
}

#[test]
fn all_installer_names_match_the_release_convention() {
    let version = Version::new(1, 0, 1);
    for (os, extension) in [("windows", "msi"), ("macos", "pkg"), ("linux", "deb")] {
        for (cpu, slug) in [("x86_64", "amd64"), ("aarch64", "arm64"), ("x86", "x86")] {
            let name = file_name(&version, os, cpu);
            if os == "macos" && cpu == "x86" {
                assert!(name.is_none());
                continue;
            }
            assert_eq!(
                name.unwrap(),
                format!("Rabbit-1.0.1-{os}-{slug}.{extension}")
            );
        }
    }
    assert!(file_name(&version, "windows", "arm").is_none());
    assert!(file_name(&version, "freebsd", "x86_64").is_none());
}

#[test]
fn require_the_current_repository_for_both_metadata_and_downloads() {
    assert_eq!(
        API,
        "https://api.github.com/repos/BangBangLab/Rabbit-Markdown/releases/latest"
    );
    assert_eq!(
        RELEASES,
        "https://github.com/BangBangLab/Rabbit-Markdown/releases"
    );
    let mut info = fixture();
    let other = "https://github.com/BangBangLab/Other/releases";
    info["html_url"] = json!(format!("{other}/tag/v1.12.0"));
    assert!(decode(&info).is_err());

    let mut info = fixture();
    let name = info["assets"][0]["name"].as_str().unwrap();
    info["assets"][0]["browser_download_url"] = json!(format!("{other}/download/v1.12.0/{name}"));
    assert!(decode(&info).unwrap().installer.is_none());
}

#[test]
fn stable_metadata_only_and_exactly_one_matching_file() {
    let release = decode(&fixture()).unwrap();
    assert!(release.version > Version::new(1, 9, 9));
    assert_eq!(release.installer.unwrap().digest, [0xaf; 32]);
    for (field, value) in [
        ("draft", json!(true)),
        ("prerelease", json!(true)),
        ("html_url", json!("https://example.org")),
        ("tag_name", json!("v1.12.0-rc.1")),
        ("tag_name", json!("v1.12.0+special")),
        ("tag_name", json!("1.12.0")),
        ("tag_name", json!("v1.12.0/extra")),
    ] {
        let mut info = fixture();
        info[field] = value;
        assert!(decode(&info).is_err());
    }
    for (field, value) in [
        ("state", json!("new")),
        ("size", json!(0)),
        ("size", json!(MAX_DOWNLOAD + 1)),
        (
            "browser_download_url",
            json!("https://example.org/download.msi"),
        ),
        ("digest", json!("sha256:xyz")),
        ("digest", json!(null)),
        ("name", json!("../Rabbit.msi")),
    ] {
        let mut info = fixture();
        info["assets"][0][field] = value;
        assert!(decode(&info).unwrap().installer.is_none());
    }
    let mut duplicate = fixture();
    duplicate["assets"]
        .as_array_mut()
        .unwrap()
        .push(fixture()["assets"][0].clone());
    assert!(decode(&duplicate).unwrap().installer.is_none());
    assert!(parse(std::io::repeat(b' '), "windows", "x86_64").is_err());
}

#[test]
#[ignore = "explicit check against the public project on GitHub"]
fn live_rabbit_release_matches_the_published_installer() {
    let info = latest().unwrap();
    let installer = info.installer.unwrap();
    assert_eq!(
        installer.name,
        file_name(&info.version, std::env::consts::OS, std::env::consts::ARCH).unwrap()
    );
    assert!(installer.size > 1024 * 1024);
}
