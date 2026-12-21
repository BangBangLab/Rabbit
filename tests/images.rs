use anyhow::Result;
use rabbit_markdown::{
    assets::{self, Images},
    buffer::Buffer,
    convert::{self, Format, clipboard, pdf, volumes},
    media,
    storage::{self, Encoding},
};
use std::{fs, path::Path};
use tempfile::tempdir;

fn name(root: &Path, url: &str) -> String {
    root.join(url)
        .file_name()
        .unwrap()
        .to_str()
        .unwrap()
        .to_owned()
}

#[test]
fn imported_assets_remain_private_and_pinned_after_binding() -> Result<()> {
    let directory = tempdir()?;
    let source = directory.path().join("原稿.docx");
    let mut imported = convert::Imported {
        text: String::new(),
        notes: vec![],
        resources: None,
    };
    assert_eq!(imported.images(&source)?.root(), directory.path());
    let private = assets::scratch()?;
    let url = assets::store_png(private.path(), b"image bytes")?;
    let stored = private.path().join(&url);
    imported.resources = Some(private);
    let images = imported.images(&source)?;
    drop(imported);
    assert_eq!(images.resolver().directory(&url).join(&url), stored);
    assert!(
        images
            .resolver()
            .directory("other.png")
            .as_os_str()
            .is_empty()
    );
    assert!(stored.is_file());
    drop(images);
    assert!(!stored.exists());
    Ok(())
}

#[test]
fn private_images_are_pinned_by_cloned_exports() -> Result<()> {
    let root = tempdir()?;
    let mut images = Images::new(root.path());
    let png = media::formula("x^2", false, false)?.png()?;
    let url = images.insert_png(&png)?;
    let source = images.resolver().directory(&url).join(&url);
    let md = format!("## 随笔\n\n![配图]({url})\n");
    let buf = Buffer::new(&md);
    let output = tempdir()?;
    let snapshot = images.clone();
    drop(images);
    assert!(source.is_file());
    assert!(!root.path().join(&url).exists());
    assert!(
        clipboard::export(md.clone(), &snapshot)?
            .html
            .contains("data:image/png")
    );
    let composed = pdf::compose(&buf, &snapshot, Default::default())?;
    assert!(composed.notes.is_empty(), "{:?}", composed.notes);
    for fmt in [
        Format::Markdown,
        Format::Word,
        Format::Pdf,
        Format::Latex,
        Format::Html,
    ] {
        let file = output.path().join(format!("示例.{}", fmt.extension()));
        let notes = convert::export_buffer(&buf, &snapshot, &file, fmt, None)?;
        assert!(
            !notes
                .iter()
                .any(|s| s.contains("找不到") || s.contains("无法读取")),
            "{notes:?}"
        );
        match fmt {
            Format::Markdown => assert_eq!(fs::read(output.path().join(&url))?, png),
            Format::Html => assert!(fs::read_to_string(&file)?.contains("data:image/png")),
            Format::Latex => assert!(fs::read_to_string(&file)?.contains("rabbit-assets/figure-")),
            Format::Word | Format::Pdf => assert!(
                convert::import(&file)?.text.contains("rabbit-assets/"),
                "{fmt:?}"
            ),
        }
    }
    let target = output.path().join("分卷");
    volumes::export(
        &buf,
        &snapshot,
        &target,
        "分卷",
        volumes::Settings::new(Format::Markdown),
        &volumes::Progress::default(),
    )?;
    assert_eq!(fs::read(target.join(&url))?, png);
    assert!(!root.path().join(&url).exists());
    drop(snapshot);
    assert!(!source.exists());
    Ok(())
}

#[test]
fn save_as_binds_only_known_files_and_checks_collisions() -> Result<()> {
    let old = tempdir()?;
    let new = tempdir()?;
    let path = old.path().join("项目.md");
    let target = new.path().join("发布.md");
    let linked = assets::store_png(old.path(), b"required")?;
    let removed = assets::store_png(old.path(), b"private")?;
    let unknown = assets::store_png(old.path(), b"unrelated")?;
    let original = Buffer::new(format!("![一]({linked})\n\n![二]({removed})"));
    let without = Buffer::new(format!("[核对图片]({linked})"));
    storage::save(&path, &original, Encoding::Utf8, None)?;
    let images = Images::new(old.path());
    let (_, images) = images.save(
        &path,
        &without,
        Some(&original),
        Encoding::Utf8,
        storage::Stamp::read(&path),
    )?;
    let (stamp, images) = images.save(&target, &without, Some(&without), Encoding::Utf8, None)?;
    assert_eq!(fs::read(new.path().join(&linked))?, b"required");
    for missing in [&removed, &unknown] {
        assert!(!new.path().join(missing).exists());
    }
    let view = images.resolver();
    assert_eq!(view.directory(&removed), old.path());
    for local in [
        linked.as_str(),
        unknown.as_str(),
        "normal/image.png",
        "../rabbit-assets/image-x.png",
    ] {
        assert_eq!(view.directory(local), new.path());
    }
    fs::write(new.path().join(&removed), b"different")?;
    assert!(
        images
            .save(
                &target,
                &original,
                Some(&without),
                Encoding::Utf8,
                Some(stamp)
            )
            .is_err()
    );
    assert_eq!(fs::read_to_string(&target)?, without.full_text()?);
    assert_eq!(fs::read(new.path().join(&removed))?, b"different");
    let third = tempdir()?;
    let (_, images) = images.save(
        &third.path().join("最终.md"),
        &original,
        Some(&without),
        Encoding::Utf8,
        None,
    )?;
    assert_eq!(fs::read(third.path().join(&removed))?, b"private");
    assert_eq!(images.resolver().directory(&removed), third.path());
    Ok(())
}

#[test]
fn real_markdown_references_only() -> Result<()> {
    let root = tempdir()?;
    let inline = assets::store_png(root.path(), b"used")?;
    let reference = assets::store_png(root.path(), b"also used")?;
    let sample = assets::store_png(root.path(), b"code")?;
    let md = format!(
        "![one]({inline})\n\n![two][ref]\n\n[ref]: {reference}\n\n[unused]: {sample}\n\n~eg~ \u{60}![ex]({sample})\u{60}\n\n~~~md\n![ex]({sample})\n~~~\n\n<!-- ![ex]({sample}) -->\n\n![bad](../{sample})\n"
    );
    let names = assets::references(&Buffer::new(md))?;
    assert_eq!(names.len(), 2);
    assert!(names.contains(&name(root.path(), &inline)));
    assert!(names.contains(&name(root.path(), &reference)));
    Ok(())
}

#[test]
fn long_document_references_cross_pages_and_ignore_giant_examples() -> Result<()> {
    let a = "rabbit-assets/image-Hello.png";
    let b = "rabbit-assets/figure-999.png";
    let sample = "rabbit-assets/image-secret.png";
    let mut text = String::from("![示意][across]\r\n\r\n");
    text.push_str(&"a long paragraph for testing.\n\n".repeat(100_000));
    text.push_str(&format!("~~~markdown\n![secret]({sample})\n"));
    text.push_str(&"line in code\n".repeat(500_000));
    text.push_str(&format!("[核对]({sample})\n~~~\n\n[Across]: {a}\n\n"));
    let pad = 64 * 1024 - text.len() % (64 * 1024);
    text.push_str(&"z".repeat(pad - 20));
    text.push_str(&format!("\n\n![尾图]({b})\n"));
    let dir = tempdir()?;
    let file = dir.path().join("长文.md");
    fs::write(&file, &text)?;
    let document = storage::open(&file)?;
    let names = assets::references(&document.buffer)?;
    assert!(names.contains("image-Hello.png"), "{names:?}");
    assert!(names.contains("figure-999.png"), "{names:?}");
    assert_eq!(names.len(), 2);
    Ok(())
}
