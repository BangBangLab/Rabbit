use super::*;
use serde_json::json;
use std::io::Cursor;

const NAME: &str = "Rabbit-1.2.0-windows-amd64.msi";

fn fixture() -> serde_json::Value {
    json!({
        "id":125, "tag_name":"v1.2.0", "prerelease":false,
        "author":{"id":PUBLISHER_ID},
        "assets":[
            {"name":"v1.2.0.zip","browser_download_url":"https://gitee.com/anbang_wang/Rabbit/archive/refs/tags/v1.2.0.zip"},
            {"name":NAME,"browser_download_url":format!("{RELEASES}/download/v1.2.0/{NAME}")},
            {"name":SUMS,"browser_download_url":format!("{RELEASES}/download/v1.2.0/{SUMS}")},
        ]
    })
}

fn catalog_from(value: &serde_json::Value) -> Result<Catalog> {
    parse(value.to_string().as_bytes(), "windows", "x86_64")
}

fn resolve(content: &str) -> Result<Installer> {
    let value = fixture();
    let catalog = catalog_from(&value)?;
    let mut files: Vec<Asset> = serde_json::from_value(value["assets"].clone())?;
    files[1].size = Some(12345);
    files[2].size = Some(content.len() as u64);
    catalog.resolve(&files, |_| {
        Ok(Box::new(Cursor::new(content.as_bytes().to_vec())))
    })
}

#[test]
fn only_accept_stable_publisher_and_exact_attachment_urls() {
    for (key, bad) in [
        ("id", json!(0)),
        ("tag_name", json!("1.2.0")),
        ("tag_name", json!("v1.2.0-rc.2")),
        ("tag_name", json!("v1.2.0+test")),
        ("author", json!({"id":1})),
        ("prerelease", json!(true)),
    ] {
        let mut value = fixture();
        value[key] = bad;
        assert!(catalog_from(&value).is_err());
    }
    for index in [1, 2] {
        let mut value = fixture();
        value["assets"][index]["browser_download_url"] = json!("https://example.org/file");
        assert!(catalog_from(&value).is_err());
        let mut value = fixture();
        value["assets"]
            .as_array_mut()
            .unwrap()
            .push(fixture()["assets"][index].clone());
        assert!(catalog_from(&value).is_err());
        let mut value = fixture();
        value["assets"].as_array_mut().unwrap().remove(index);
        assert!(catalog_from(&value).is_err());
    }
    let mut value = fixture();
    value["assets"][1]["browser_download_url"] = json!(format!(
        "https://gitee.com/anbang_wang/rabbit/releases/download/v1.2.0/{NAME}"
    ));
    assert_eq!(catalog_from(&value).unwrap().version, Version::new(1, 2, 0));
}

#[test]
fn read_exactly_one_checksum_for_the_native_package() {
    let hash = "9e".repeat(32);
    let line = format!("{hash}  {NAME}\r\n");
    let valid = resolve(&format!("\u{feff}{hash}  other.tar.gz\r\n{line}")).unwrap();
    assert_eq!(valid.digest, [0x9e; 32]);
    assert_eq!(valid.source, Source::Gitee);
    assert_eq!(valid.size, 12345);
    assert_eq!(valid.name, NAME);
    for bad in [
        line.repeat(2),
        format!("bad  {NAME}"),
        format!("{hash}  x/{NAME}"),
        format!("{hash}  {NAME}.zip"),
        "a".repeat(MAX_SUMS as usize + 1),
    ] {
        assert!(resolve(&bad).is_err());
    }
}

#[test]
#[ignore = "check actual published metadata, attachments and checksums on both services"]
fn live_mirror_matches_github() {
    let primary = crate::app::updates::github::latest().unwrap();
    let mirror = release(&primary.version).unwrap().installer.unwrap();
    let upstream = primary.installer.unwrap();
    assert_eq!(mirror.name, upstream.name);
    assert_eq!(mirror.size, upstream.size);
    assert_eq!(mirror.digest, upstream.digest);
}
