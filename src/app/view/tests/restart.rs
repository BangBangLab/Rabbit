use super::*;
use crate::app::{Cmd, resume::Snapshot};
use rabbit_markdown::recovery::Draft;
use std::fs;

fn transfer(h: &Harness) -> Snapshot {
    let snapshot = h.app.restart_snapshot().unwrap();
    let bytes = serde_json::to_vec(&snapshot).unwrap();
    serde_json::from_slice(&bytes).unwrap()
}

#[test]
fn update_restores_more_than_eight_tabs_in_order_without_turning_on_history() {
    let root = tempfile::tempdir().unwrap();
    let mut h = Harness::new("");
    h.app.prefs.history.record = false;
    h.app.workspace.root = Some(root.path().to_owned());
    let mut paths = vec![];
    for index in 0..11 {
        let path = root.path().join(format!("第 {index} 章.md"));
        fs::write(&path, "原始内容\n\n".repeat(180)).unwrap();
        h.app.open(path.clone());
        h.drain();
        paths.push(path);
    }
    h.app.apply(Cmd::Guide);
    h.app.apply(Cmd::New);
    h.app.switch(7);
    h.app.apply(Cmd::Split);
    h.key(Key::F6, Modifiers::NONE);
    let tab = h.app.tab_mut();
    tab.view.jump(720);
    tab.edit.mov(420, false);
    tab.split.as_mut().unwrap().ratio = 0.42;
    tab.remote_images = Some(false);
    h.idle();
    let (top, head) = (h.view().anchor, h.editor().sel.head);
    let snapshot = transfer(&h);
    let mut next = Harness::new("");
    next.app.prefs.history.record = false;
    next.app.begin_restart(snapshot);
    next.drain();
    next.idle();
    assert_eq!(next.app.session.tabs().len(), 13);
    for (tab, path) in next.app.session.tabs().iter().zip(&paths) {
        assert_eq!(tab.file.as_ref(), Some(path));
    }
    assert!(next.app.session.tabs()[11].demo && next.app.session.tabs()[12].is_blank());
    assert_eq!(next.app.workspace.root.as_deref(), Some(root.path()));
    assert_eq!(next.app.session.active_index(), 7);
    assert_eq!(next.view().anchor, top);
    assert_eq!(next.editor().sel, Selection::at(head));
    assert!(next.view().source);
    assert_eq!(next.app.tab().remote_images, Some(false));
    assert!((next.app.tab().split.as_ref().unwrap().ratio - 0.42).abs() < 0.001);
    assert!(!next.app.prefs.history.record && !next.app.prefs.history.reopen);
    assert!(next.app.prefs.recent.is_empty());
    next.app.finish_session();
    assert!(!next.app.prefs.has_session());
}

#[test]
fn restart_does_not_capture_unprotected_edits_and_restores_a_real_recovery_slot() {
    let directory = tempfile::tempdir().unwrap();
    let snapshot = {
        let mut h = Harness::new("");
        h.app.tab_mut().edit.insert("没有保存到原文件的内容");
        assert!(h.app.restart_snapshot().is_err());
        let draft = Draft::create(directory.path()).unwrap();
        let tab = h.app.tab_mut();
        draft
            .write_with_images(tab.recovery_info(), &tab.edit.buf, None, &tab.images)
            .unwrap();
        tab.draft = Some(draft);
        tab.protected = Some(tab.edit.revision);
        h.app.apply(Cmd::Split);
        let snapshot = transfer(&h);
        assert!(
            !serde_json::to_string(&snapshot)
                .unwrap()
                .contains("没有保存到原文件的内容")
        );
        h.app.tab_mut().edit.insert("更新");
        assert!(h.app.restart_snapshot().is_err());
        snapshot
    };
    let mut next = Harness::new("");
    next.app.draft_dir = Some(directory.path().to_owned());
    next.app.restore_drafts();
    next.app.begin_restart(snapshot);
    next.drain();
    assert_eq!(next.text(), "没有保存到原文件的内容");
    assert!(next.editor().dirty());
    assert!(next.app.tab().split.is_some());
    assert_eq!(next.app.session.tabs().len(), 1);
}

#[test]
fn restart_does_not_reapply_a_stale_position_or_drop_new_input() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("原稿.md");
    fs::write(&path, "写了一些文字").unwrap();
    let snapshot = {
        let mut h = Harness::new("");
        h.app.open(path.clone());
        h.drain();
        h.app.tab_mut().edit.mov(9, false);
        transfer(&h)
    };
    fs::write(&path, "磁盘内容变了，文件更长。").unwrap();
    let mut next = Harness::new("");
    next.app.begin_restart(snapshot);
    next.app.tab_mut().edit.insert("此时用户已经开始打字");
    next.drain();
    assert_eq!(next.text(), "此时用户已经开始打字");
    assert_eq!(next.app.session.tabs().len(), 2);
    let old = next
        .app
        .session
        .tabs()
        .iter()
        .find(|tab| tab.file.as_ref() == Some(&path))
        .unwrap();
    assert_eq!(old.edit.sel.head, 0);
}
