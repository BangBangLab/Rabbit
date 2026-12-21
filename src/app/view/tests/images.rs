use super::*;
use rabbit_markdown::{assets, media, storage::Encoding};
use std::fs;

fn picture(h: &mut Harness) -> String {
    let art = media::formula("x^2", false, false).unwrap();
    h.app
        .tab_mut()
        .insert_image(&art.png().unwrap(), "临时配图")
        .unwrap();
    h.idle();
    let names = assets::references(&h.editor().buf).unwrap();
    assert_eq!(names.len(), 1);
    format!("rabbit-assets/{}", names.iter().next().unwrap())
}

#[test]
fn save_as_preserves_undo_without_publishing_removed_pictures() {
    for during_save in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let note = dir.path().join("初稿.md");
        let mut h = Harness::new("开头\n");
        h.key(Key::End, CTRL);
        let url = picture(&mut h);
        let temp_path = h.app.tab().images.resolver().directory(&url).join(&url);
        let original = fs::read(&temp_path).unwrap();
        let with_image = h.text();
        h.key(Key::A, CTRL);
        h.event(Event::Text("删去配图".into()));
        assert_eq!(h.text(), "删去配图");
        h.app.save_to(note.clone(), Encoding::Utf8, false);
        if during_save {
            h.app.tab_mut().edit.undo();
        }
        h.drain();
        assert_eq!(h.editor().dirty(), during_save);
        assert!(!dir.path().join("rabbit-assets").exists());
        assert_eq!(fs::read_to_string(&note).unwrap(), "删去配图");
        if !during_save {
            h.key(Key::Z, CTRL);
        }
        assert_eq!(h.text(), with_image);
        assert!(media::picture(&url, &h.app.tab().images).is_ok());
        h.key(Key::Y, CTRL);
        assert_eq!(h.text(), "删去配图");
        h.key(Key::Z, CTRL);
        h.key(Key::S, CTRL);
        h.drain();
        assert_eq!(fs::read_to_string(&note).unwrap(), with_image);
        assert_eq!(fs::read(dir.path().join(&url)).unwrap(), original);
        assert_eq!(h.app.tab().images.resolver().directory(&url), dir.path());
        drop(h);
        assert!(!temp_path.exists());
    }
}

#[test]
fn unsaved_images_in_existing_document_survive_crash_and_keep_relative_links() {
    let dir = tempfile::tempdir().unwrap();
    let note = dir.path().join("正文.md");
    let root = dir.path().join("drafts");
    fs::write(&note, "![普通配图](原图.png)\n").unwrap();
    fs::write(
        dir.path().join("原图.png"),
        media::formula("y", false, false).unwrap().png().unwrap(),
    )
    .unwrap();
    let url;
    let text;
    {
        let mut h = Harness::new("");
        h.app.draft_dir = Some(root.clone());
        h.app.open(note.clone());
        h.drain();
        h.key(Key::End, CTRL);
        url = picture(&mut h);
        text = h.text();
        h.app.tab_mut().dirty_since -= Duration::from_secs(4);
        h.idle();
        h.drain();
        assert_eq!(h.app.tab().protected, Some(h.editor().revision));
        assert!(!dir.path().join(&url).exists());
    }
    let mut h = Harness::new("");
    h.app.draft_dir = Some(root.clone());
    h.app.restore_drafts();
    h.drain();
    assert_eq!(h.text(), text);
    assert!(h.editor().dirty());
    for link in ["原图.png", &url] {
        assert!(media::picture(link, &h.app.tab().images).is_ok());
    }
    assert!(!dir.path().join(&url).exists());
    h.key(Key::S, CTRL);
    h.drain();
    assert!(dir.path().join(&url).is_file());
    assert_eq!(fs::read_to_string(&note).unwrap(), text);
    assert!(!h.editor().dirty());
    drop(h);
    assert!(
        rabbit_markdown::recovery::Draft::discover(&root)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn review_and_package_do_not_change_selection_or_capture_later_edits() {
    use crate::app::Cmd;
    use rabbit_markdown::assets::bundle::Plan;
    use std::io::Read;
    let dir = tempfile::tempdir().unwrap();
    let note = dir.path().join("图册.md");
    let source = "![题图](题图.png)\n\n文字";
    fs::write(&note, source).unwrap();
    fs::write(
        dir.path().join("题图.png"),
        media::formula("x+y", false, false).unwrap().png().unwrap(),
    )
    .unwrap();
    let mut h = Harness::new("");
    h.app.open(note);
    h.drain();
    h.key(Key::A, CTRL);
    let selection = h.editor().sel;
    h.app.apply(Cmd::Bundle);
    h.until(
        |h| matches!(h.app.overlays.dialog.as_ref(),Some(Dialog::Bundle(panel)) if panel.ready()),
    );
    h.idle();
    h.idle();
    let count = |h: &Harness| match h.app.overlays.dialog.as_ref() {
        Some(Dialog::Bundle(panel)) => panel.included(),
        _ => panic!("bundle review unexpectedly closed"),
    };
    assert_eq!(count(&h), 1);
    h.click(pos2(360., 395.));
    assert_eq!(count(&h), 0);
    h.click(pos2(360., 395.));
    assert_eq!(count(&h), 1);
    h.event(Event::Text("不能写到文稿".into()));
    h.key(Key::Escape, Modifiers::NONE);
    assert!(h.app.overlays.dialog.is_none());
    assert_eq!(h.editor().sel, selection);
    assert_eq!(h.text(), source);
    let target = dir.path().join("结果.zip");
    let plan = Plan::inspect(
        h.editor().buf.clone(),
        h.app.tab().images.clone(),
        "图册.md",
        |_| Ok(()),
    )
    .unwrap();
    h.app.write_bundle(plan, target.clone());
    h.event(Event::Text("下一版".into()));
    h.drain();
    assert_eq!(h.text(), "下一版");
    assert!(h.editor().dirty() && h.app.packing.is_none());
    let mut zip = zip::ZipArchive::new(fs::File::open(target).unwrap()).unwrap();
    assert_eq!(zip.len(), 2);
    let mut text = String::new();
    zip.by_name("图册.md")
        .unwrap()
        .read_to_string(&mut text)
        .unwrap();
    assert_eq!(text, source);
}
