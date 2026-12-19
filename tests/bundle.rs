use anyhow::{Result, bail};
use rabbit_markdown::{
    assets::{
        Images,
        bundle::{Plan, Step},
    },
    buffer::Buffer,
    media,
    storage::{self, Stamp},
};
use std::{
    fs::{self, File},
    io::Read,
};
use tempfile::tempdir;
use zip::ZipArchive;

#[test]
fn only_explicit_images_are_in_the_zip() -> Result<()> {
    let dir = tempdir()?;
    let root = dir.path();
    let png = media::formula("y", false, false)?.png()?;
    let mut images = Images::new(root);
    let paste = images.insert_png(&png)?;
    fs::create_dir_all(root.join("插图/章节"))?;
    for name in [
        "插图/章节/北 湖.png",
        "照片.png",
        "私密.png",
        "朋友.png",
        "排除.png",
    ] {
        fs::write(root.join(name), &png)?;
    }
    let md = format!(
        "# 城市散步\r\n\r\n![a](插图/章节/北%20湖.png)\r\n\r\n![b](<插图/章节/北 湖.png> \"图\")\r\n\r\n![c][图二]\r\n\r\n[图二]: 照片.png\r\n\r\n[朋友](朋友.png)\r\n\r\n~~~md\r\n![例子](私密.png)\r\n~~~\r\n\r\n![粘贴]({paste})\r\n\r\n![不想公开](排除.png)\r\n"
    );
    let mut plan = Plan::inspect(Buffer::new(&md), images, "作者的观察.md", |_| Ok(()))?;
    assert_eq!(plan.count(), 4);
    assert_eq!(plan.items().len(), 4);
    let excluded = plan
        .items()
        .iter()
        .position(|i| i.name() == "排除.png")
        .unwrap();
    plan.select(excluded, false);
    plan.select(excluded, false);
    assert_eq!(plan.count(), 3);
    assert_eq!(plan.bytes(), (md.len() + 3 * png.len()) as u64);
    let target = root.join("分发.zip");
    plan.write(&target, None, |_| Ok(()))?;
    let mut zip = ZipArchive::new(File::open(&target)?)?;
    assert_eq!(zip.len(), 4);
    let mut source = String::new();
    zip.by_name("作者的观察.md")?.read_to_string(&mut source)?;
    assert_eq!(source, md);
    for path in ["插图/章节/北 湖.png", "照片.png", &paste] {
        let mut data = vec![];
        zip.by_name(path)?.read_to_end(&mut data)?;
        assert_eq!(data, png);
    }
    Ok(())
}

#[test]
fn archive_limits_paths_and_rejects_disguised_non_images() -> Result<()> {
    let dir = tempdir()?;
    let base = dir.path().join("稿件");
    fs::create_dir(&base)?;
    let png = media::formula("x", false, false)?.png()?;
    fs::write(dir.path().join("私密.png"), &png)?;
    fs::write(base.join("伪造.png"), b"unrelated user content")?;
    fs::write(
        base.join("脚本.svg"),
        r#"<svg xmlns="http://www.w3.org/2000/svg"><script>hello</script></svg>"#,
    )?;
    fs::write(
        base.join("空白.svg"),
        r#"<svg xmlns="http://www.w3.org/2000/svg"><rect width="8" height="8"/></svg>"#,
    )?;
    fs::write(base.join(".hidden.png"), &png)?;
    let md = "![a](../私密.png)\n![b](%2e%2e%2f私密.png)\n![c](https://example.org/img.png?t=1)\n![d](file:///private.png)\n![e](C:/private.png)\n![f](伪造.png)\n![g](没有.png)\n![h](脚本.svg)\n![i](.hidden.png)\n![j](CON.png)\n![k](空白.svg)\n";
    let plan = Plan::inspect(
        Buffer::new(md),
        Images::new(&base),
        "../CON.txt",
        |_| Ok(()),
    )?;
    assert_eq!(plan.document(), "文稿.md");
    assert_eq!(plan.items().len(), 11);
    assert_eq!(plan.count(), 1);
    assert!(
        plan.items()
            .iter()
            .all(|item| item.problem().is_some() || item.name() == "空白.svg")
    );
    let target = base.join("共享.zip");
    plan.write(&target, None, |_| Ok(()))?;
    let mut zip = ZipArchive::new(File::open(target)?)?;
    assert_eq!(zip.len(), 2);
    assert!(zip.by_name("空白.svg").is_ok());
    Ok(())
}

#[test]
fn interrupted_exports_and_stale_images_never_replace_previous_archive() -> Result<()> {
    let dir = tempdir()?;
    let target = dir.path().join("公开.zip");
    let image = dir.path().join("图.png");
    fs::write(&target, b"previous")?;
    fs::write(&image, media::formula("x", false, false)?.png()?)?;
    let md = format!("# 读书\n\n![插图](图.png)\n\n{}", "字\n\n".repeat(120000));
    let plan = Plan::inspect(Buffer::new(md), Images::new(dir.path()), "书稿", |_| {
        Ok(())
    })?;
    let stamp = Stamp::read(&target);
    assert!(plan.write(&target, None, |_| Ok(())).is_err());
    assert!(
        plan.write(&target, stamp, |s| {
            if matches!(s,Step::Writing(n,_) if n>1024) {
                bail!("cancelled")
            }
            Ok(())
        })
        .is_err()
    );
    assert_eq!(fs::read(&target)?, b"previous");
    fs::write(&image, media::formula("x^2", false, false)?.png()?)?;
    assert!(plan.write(&target, stamp, |_| Ok(())).is_err());
    assert_eq!(fs::read(&target)?, b"previous");
    assert_eq!(fs::read_dir(dir.path())?.count(), 2);
    Ok(())
}

#[test]
fn large_source_is_paged_and_interruptible() -> Result<()> {
    let dir = tempdir()?;
    let file = dir.path().join("大型.md");
    fs::write(&file, "雪景\n\n".repeat(1_200_000))?;
    let source = storage::open(&file)?;
    let plan = Plan::inspect(source.buffer, Images::new(dir.path()), "大型.md", |s| {
        if matches!(s,Step::Scanning(n,_) if n>0) {
            bail!("cancelled")
        }
        Ok(())
    });
    assert!(plan.is_err());
    Ok(())
}
