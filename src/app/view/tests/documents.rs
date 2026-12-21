use super::*;

#[test]
fn simulate_crash_restore_then_save_newer_edits() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("drafts");
    let path = dir.path().join("文稿.md");
    std::fs::write(&path, "有待修改").unwrap();
    {
        let mut h = Harness::new("");
        h.app.draft_dir = Some(root.clone());
        h.app.open(path.clone());
        h.drain();
        h.key(Key::End, CTRL);
        h.event(Event::Text(" 已修改".into()));
        h.app.tab_mut().dirty_since -= Duration::from_secs(4);
        h.idle();
        h.drain();
        assert_eq!(h.app.tab().protected, Some(h.editor().revision));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "有待修改");
        // Drop the unsaved state without sending a clean close.
    }
    let mut h = Harness::new("");
    h.app.draft_dir = Some(root.clone());
    h.app.restore_drafts();
    h.drain();
    assert_eq!(h.text(), "有待修改 已修改");
    assert!(h.editor().dirty());
    assert_eq!(h.editor().sel.head, h.editor().buf.len());
    h.key(Key::S, CTRL);
    h.event(Event::Text("！".into()));
    h.drain();
    assert!(h.editor().dirty());
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "有待修改 已修改");
    h.key(Key::S, CTRL);
    h.drain();
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "有待修改 已修改！");
    assert!(!h.editor().dirty());
    drop(h);
    assert!(
        rabbit_markdown::recovery::Draft::discover(&root)
            .unwrap()
            .is_empty()
    );
}

#[test]
fn new_always_opens_distinct_documents() {
    let mut h = Harness::new("");
    h.key(Key::N, CTRL);
    h.key(Key::N, CTRL);
    assert_eq!(h.app.session.tabs().len(), 3);
    assert_eq!(h.app.tab().title, "未命名 3.md");
    h.key(Key::Tab, CTRL);
    assert_eq!(h.app.tab().title, "未命名.md");
}

#[test]
fn detects_external_edit_and_requires_explicit_reload_when_dirty() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("共享.md");
    std::fs::write(&path, "初稿").unwrap();
    let mut h = Harness::new("");
    h.app.open(path.clone());
    h.drain();
    std::fs::write(&path, "其他软件改的稿件").unwrap();
    h.app.tab_mut().last_check -= Duration::from_secs(4);
    h.idle();
    let now = std::time::Instant::now();
    while h.app.tab().checking {
        assert!(now.elapsed().as_secs() < 4);
        h.idle();
    }
    assert!(h.app.tab().external.is_some());
    assert_eq!(h.text(), "初稿");
    h.app.apply(crate::app::Cmd::Reload);
    h.drain();
    assert_eq!(h.text(), "其他软件改的稿件");
    h.event(Event::Text("待审".into()));
    h.app.apply(crate::app::Cmd::Reload);
    assert!(matches!(h.app.overlays.dialog, Some(Dialog::Reload(_))));
    h.key(Key::Escape, Modifiers::NONE);
    assert!(h.editor().dirty() && h.text().contains("待审"));
}

#[test]
fn cancelling_an_open_job_discards_even_a_queued_result() {
    let mut h = Harness::new("未完成的草稿");
    h.key(Key::End, CTRL);
    h.event(Event::Text("。".into()));
    let path =
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("docs/examples/研究笔记.pdf");
    h.app.open(path.clone());
    assert_eq!(h.app.loading.len(), 1);
    h.app.loading[0].pdf.as_ref().unwrap().cancel();
    h.until(|h| h.app.loading.is_empty());
    assert_eq!(h.app.jobs.pending(), 0);
    assert_eq!(h.app.session.tabs().len(), 1);
    assert!(h.app.reports.available());
    assert!(h.app.overlays.dialog.is_none());
    assert_eq!(h.text(), "未完成的草稿。");
    h.app.open(path);
    h.until(|h| h.app.loading.is_empty());
    assert_eq!(h.app.session.tabs().len(), 2);
    assert!(h.text().contains("读懂公式"));
    h.app.apply(crate::app::Cmd::Reports);
    h.idle();
    h.idle();
    assert!(matches!(h.app.overlays.dialog, Some(Dialog::Reports)));
    h.key(Key::Escape, Modifiers::NONE);
    assert!(h.app.overlays.dialog.is_none());
}
