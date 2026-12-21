use super::*;
use crate::app::{
    Cmd,
    jobs::{Completion, Message},
    links::Route,
};
use rabbit_markdown::storage::Encoding;
use std::fs;

#[test]
fn positions_follow_split_and_scroll_but_never_replace_a_previous_selection() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("长篇.md");
    let line = "这是第几页？ **读到这里** 🐇\r\n";
    let original = line.repeat(110_000);
    fs::write(&path, &original).unwrap();
    let mut h = Harness::new("");
    h.app.open(path.clone());
    h.drain();
    h.key(Key::Slash, CTRL_SHIFT);
    h.key(Key::F6, Modifiers::NONE);
    assert!(h.view().source);
    let start = line.len() * 104_000;
    let head = start + "这是".len();
    let tab = h.app.tab_mut();
    tab.edit.select(start, head);
    tab.view.jump(start + line.len() * 87);
    tab.split.as_mut().unwrap().ratio = 0.415;
    h.idle();
    h.wheel(pos2(325., 327.), -375., Modifiers::NONE);
    for _ in 0..8 {
        h.idle();
    }
    let (top, offset) = (h.view().anchor, h.view().offset);
    assert!(top > start + line.len() * 87);
    h.key(Key::W, CTRL);
    assert!(h.app.tab().is_blank());
    h.key(Key::T, CTRL_SHIFT);
    h.drain();
    h.idle();
    assert_eq!(h.app.tab().file, Some(path.clone()));
    assert!(h.view().source);
    assert!((h.app.tab().split.as_ref().unwrap().ratio - 0.415).abs() < 0.001);
    assert_eq!(h.view().anchor, top);
    assert!((h.view().offset - offset).abs() < 1.);
    assert_eq!(h.editor().sel, Selection::at(head));
    assert!(!h.editor().dirty());
    h.event(Event::Text("续写".into()));
    assert_eq!(h.editor().buf.text(start..head + "续写".len()), "这是续写");
    h.key(Key::Z, CTRL);
    h.key(Key::W, CTRL);
    // An index worker may still own the previous file for the duration
    // of its final read. Publish a new version using an atomic replacement.
    rabbit_markdown::storage::save(
        &path,
        &rabbit_markdown::buffer::Buffer::new("新内容"),
        Encoding::Utf8,
        rabbit_markdown::storage::Stamp::read(&path),
    )
    .unwrap();
    h.app.open(path);
    h.drain();
    assert_eq!(h.editor().sel, Selection::at(0));
    assert!(!h.view().source);
    assert!(h.app.tab().split.is_none());
}

#[test]
fn resume_legacy_preview_waits_for_whole_file_and_respects_input() {
    let dir = tempfile::tempdir().unwrap();
    for edited in [false, true] {
        let path = dir.path().join(format!("记录{edited}.md"));
        let mut h = Harness::new("");
        let mut done = delayed_open(&mut h, &path);
        let Completion::Opened(_, Ok((full, _))) = &mut done else {
            panic!()
        };
        let end = full.edit.buf.len();
        full.edit.mov(end, false);
        full.view.source = true;
        h.app.prefs.remember(path);
        h.app.prefs.capture(full);
        if edited {
            h.event(Event::Text("插入".into()));
        }
        h.app.jobs.sender().send(Message::Done(done)).unwrap();
        h.drain();
        if edited {
            assert!(!h.view().source);
            assert_eq!(h.editor().sel.head, "插入".len());
            assert!(h.text().starts_with("插入正文"));
        } else {
            assert!(h.view().source);
            assert_eq!(h.editor().sel.head, end);
        }
        assert!(h.text().ends_with("尾声"));
    }
}

#[test]
fn session_serialization_keeps_order_active_file_and_encoding_not_text() {
    let dir = tempfile::tempdir().unwrap();
    let paths = ["一.md", "二.txt", "三.mkd"].map(|name| dir.path().join(name));
    let mut h = Harness::new("");
    let body = "正文绝不能出现在设置里";
    for (i, path) in paths.iter().enumerate() {
        if i == 1 {
            let mut data = vec![b'a'; 2 * 1024 * 1024];
            data.extend_from_slice(&encoding_rs::GB18030.encode(body).0);
            fs::write(path, data).unwrap();
            h.app.open(path.clone());
            h.drain();
            h.until(|h| h.editor().buf.bad_encoding());
            h.idle();
            h.key(Key::Escape, Modifiers::NONE);
            h.app.apply(Cmd::ReopenAs(Encoding::Gb18030));
        } else {
            fs::write(path, body).unwrap();
            h.app.open(path.clone());
        }
        h.drain();
        assert!(h.app.overlays.dialog.is_none());
        h.key(Key::End, CTRL);
        assert_eq!(h.editor().sel.head, h.editor().buf.len());
    }
    h.app.switch(1);
    h.app.apply(Cmd::ReopenSession);
    h.app.prepare_exit();
    h.app.switch(0); // Quit prompts must not change the next startup tab.
    h.app.finish_session();
    let data = serde_json::to_string(&h.app.prefs).unwrap();
    assert!(!data.contains(body));
    let mut next = Harness::new("");
    next.app.prefs = serde_json::from_str(&data).unwrap();
    next.app.begin_session();
    assert_eq!(next.app.loading.len(), 1);
    assert_eq!(next.app.loading[0].path, paths[1]);
    next.drain();
    assert_eq!(next.app.session.tabs().len(), 3);
    for (tab, path) in next.app.session.tabs().iter().zip(&paths) {
        assert_eq!(tab.file.as_ref(), Some(path));
        assert_eq!(tab.edit.sel.head, tab.edit.buf.len());
    }
    assert_eq!(next.app.session.active_index(), 1);
    assert_eq!(next.app.tab().encoding, Encoding::Gb18030);
    assert!(next.text().ends_with(body));
    assert!(next.editor().buf.writable());
    assert!(next.app.overlays.dialog.is_none());
    next.app.apply(Cmd::RecordRecent);
    next.app.finish_session();
    let data = serde_json::to_string(&next.app.prefs).unwrap();
    assert!(!data.contains("二.txt"));
    assert!(next.app.prefs.recent.is_empty());
    assert!(!next.app.prefs.has_session());
}

#[test]
fn resume_draft_wins_missing_files_are_skipped_and_explicit_route_wins() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = Harness::new("");
    let paths = ["一.md", "二.txt", "三.md"].map(|name| dir.path().join(name));
    for path in &paths {
        fs::write(path, "开篇\n\n# 答案\n\n正文").unwrap();
        h.app.open(path.clone());
        h.drain();
        h.key(Key::End, CTRL);
    }
    h.app.apply(Cmd::ReopenSession);
    h.app.finish_session();
    let mut next = Harness::new("");
    next.app.prefs = h.app.prefs;
    fs::remove_file(&paths[2]).unwrap();
    let (mut draft, _) = Tab::open(&paths[0]).unwrap();
    draft.edit.mov("开篇".len(), false);
    next.app.jobs.simulate_file_start();
    next.app.begin_session();
    assert!(next.app.loading.is_empty());
    next.app
        .jobs
        .sender()
        .send(Message::Done(Completion::Recovered(Ok((
            vec![draft],
            vec![],
        )))))
        .unwrap();
    next.drain();
    assert_eq!(next.app.session.tabs().len(), 2);
    assert_eq!(next.app.tab().file.as_ref(), Some(&paths[0]));
    assert_eq!(next.editor().sel.head, "开篇".len());
    assert!(next.app.overlays.dialog.is_none());
    next.app.close(1);
    let route = Route {
        origin: next.app.tab().id,
        fragment: "答案".into(),
        location: None,
    };
    next.app.open_at(paths[1].clone(), Some(route));
    next.drain();
    assert_eq!(next.editor().sel.head, "开篇\n\n".len());
    next.app.apply(Cmd::ClearRecent);
    next.key(Key::W, CTRL);
    next.key(Key::T, CTRL_SHIFT);
    assert_eq!(next.app.jobs.pending(), 0);
    next.app.finish_session();
    assert!(
        !serde_json::to_string(&next.app.prefs)
            .unwrap()
            .contains("一.md")
    );
}

#[test]
fn closing_during_indexing_releases_the_old_file_handle() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("关闭中.md");
    fs::write(&path, "# 长文\n内容 🐇\n".repeat(480_000)).unwrap();
    let mut h = Harness::new("");
    h.app.open(path.clone());
    h.drain();
    h.key(Key::W, CTRL);
    assert!(h.app.tab().is_blank());
    let start = std::time::Instant::now();
    loop {
        match fs::OpenOptions::new().write(true).open(&path) {
            Ok(_) => break,
            Err(error)
                if cfg!(windows)
                    && error.raw_os_error() == Some(32)
                    && start.elapsed() < Duration::from_secs(3) =>
            {
                std::thread::yield_now();
                h.idle();
            }
            Err(error) => panic!("file not released after closing: {error}"),
        }
    }
}
