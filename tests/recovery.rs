use rabbit_markdown::{
    assets,
    buffer::Buffer,
    recovery::{Draft, Info},
    storage,
};
use tempfile::tempdir;
fn info() -> Info {
    Info {
        title: "未命名.md".into(),
        file: None,
        stamp: None,
        encoding: storage::Encoding::Utf8,
        crlf: true,
        anchor: 1,
        head: 2,
        source: false,
    }
}
#[test]
fn draft_lock_images_and_cleanup() -> anyhow::Result<()> {
    let root = tempdir()?;
    let draft = Draft::create(root.path())?;
    let temp = assets::scratch()?;
    let image = assets::store_png(temp.path(), b"resource-bytes")?;
    let text = format!("文档\r\n![图]({image})");
    let buf = Buffer::new(&text);
    draft.write(info(), &buf, None, Some(&temp))?;
    let path = draft.path();
    assert!(path.is_file());
    assert!(Draft::discover(root.path())?.is_empty());
    drop(temp);
    drop(draft);
    let mut drafts = Draft::discover(root.path())?;
    assert_eq!(drafts.len(), 1);
    let recovered = drafts.pop().unwrap().read()?;
    assert_eq!(recovered.buffer.full_text()?, text);
    assert!(recovered.info.crlf);
    assert_eq!(
        std::fs::read(recovered.resources.as_ref().unwrap().path().join(image))?,
        b"resource-bytes"
    );
    recovered.draft.forget();
    drop(recovered);
    assert!(!path.exists());
    Ok(())
}
#[test]
fn changed_disk_does_not_receive_stale_deltas() -> anyhow::Result<()> {
    for large in [false, true] {
        let root = tempdir()?;
        let path = root.path().join("重要.md");
        let n = if large { 20 * 1024 * 1024 } else { 400 };
        std::fs::write(&path, "a".repeat(n))?;
        let orig = storage::open(&path)?;
        let mut current = orig.buffer.clone();
        current.splice(n - 1..n, "新内容");
        let draft = Draft::create(root.path())?;
        let mut info = info();
        info.file = Some(path.clone());
        info.stamp = Some(orig.stamp);
        draft.write(info, &current, Some(&orig.buffer), None)?;
        assert!(draft.path().metadata()?.len() < 2048);
        let recovered = draft.clone().read()?;
        assert_eq!(recovered.buffer.len(), n - 1 + "新内容".len());
        assert_eq!(recovered.buffer.text(n - 1..n + 8), "新内容");
        drop(recovered);
        storage::save(
            &path,
            &Buffer::new("外部版本"),
            storage::Encoding::Utf8,
            Some(orig.stamp),
        )?;
        if large {
            assert!(draft.clone().read().is_err());
            assert!(draft.path().exists());
        } else {
            let recovered = draft.clone().read()?;
            assert!(recovered.info.file.is_none() && recovered.conflict);
            assert_eq!(recovered.buffer.full_text()?, current.full_text()?);
        }
        assert_eq!(std::fs::read_to_string(&path)?, "外部版本");
        draft.forget();
    }
    Ok(())
}
