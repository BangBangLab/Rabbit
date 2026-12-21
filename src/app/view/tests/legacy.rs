use super::*;
use crate::app::jobs::{Completion, Message};

#[test]
fn editable_legacy_preview_keeps_tail_across_undo_redo_and_save() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("夜读.md");
    let mut h = Harness::new("");
    let done = delayed_open(&mut h, &path);
    let full = "正文\r\n尚未读取的部分 🐇\r\n尾声";
    h.event(Event::Text("开头".into()));
    h.key(Key::End, CTRL);
    h.event(Event::Text("第二处".into()));
    h.key(Key::Z, CTRL);
    assert_eq!(h.text(), "开头正文\r\n");
    h.key(Key::S, CTRL);
    h.key(Key::P, CTRL);
    assert!(h.app.overlays.print.is_none());
    assert!(!h.app.tab().saving);
    let info = h.app.tab().recovery_info();
    assert!(info.file.is_none() && info.stamp.is_none() && info.title.contains("摘录"));
    assert_eq!(h.app.jobs.pending(), 1);
    let id = h.app.tab().id;
    h.key(Key::Slash, CTRL_SHIFT);
    h.key(Key::N, CTRL);
    h.app.jobs.sender().send(Message::Done(done)).unwrap();
    h.idle();
    assert!(h.app.tab().is_blank());
    assert_eq!(h.app.session.tabs().len(), 2);
    h.app.switch(0);
    assert_eq!(h.app.tab().id, id);
    assert!(h.app.tab().reading.is_none());
    assert_eq!(h.text(), format!("开头{full}"));
    h.key(Key::Z, CTRL);
    assert_eq!(h.text(), full);
    assert!(!h.editor().dirty());
    h.key(Key::Z, CTRL_SHIFT);
    h.key(Key::Z, CTRL_SHIFT);
    assert_eq!(
        h.text(),
        format!("开头{}", full.replace("尚未", "第二处尚未"))
    );
    h.key(Key::S, CTRL);
    h.drain();
    let saved = rabbit_markdown::storage::open(&path).unwrap();
    assert_eq!(saved.buffer.full_text().unwrap(), h.text());
    assert_eq!(saved.encoding, rabbit_markdown::storage::Encoding::Utf16Be);
    assert!(!h.editor().dirty());
}

#[test]
fn cancel_legacy_read_detaches_edits_close_never_reopens_and_failure_preserves_file() {
    for case in ["cancel", "failure", "closed", "clean-cancel"] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("长文.md");
        let mut h = Harness::new("");
        let mut done = delayed_open(&mut h, &path);
        let original = std::fs::read(&path).unwrap();
        let progress = h.app.tab().reading.clone().unwrap();
        let dirty = matches!(case, "cancel" | "failure");
        if dirty {
            h.event(Event::Text("有改动".into()));
        }
        match case {
            "failure" => done = Completion::Opened(path.clone(), Err("尾部解码失败".into())),
            "closed" => h.key(Key::W, CTRL),
            _ => h.click(pos2(1032., 121.)),
        }
        if case != "failure" {
            assert!(progress.cancelled(), "{case}");
        }
        h.app.jobs.sender().send(Message::Done(done)).unwrap();
        h.idle();
        assert_eq!(h.app.jobs.pending(), 0);
        assert!(h.app.loading.is_empty());
        assert_eq!(h.app.session.tabs().len(), 1);
        let tab = h.app.tab();
        assert!(tab.file.is_none() && tab.stamp.is_none() && tab.reading.is_none());
        if dirty {
            assert!(tab.edit.dirty() && tab.title.contains("开头摘录"));
            assert_eq!(h.text(), "有改动正文\r\n");
            h.key(Key::Escape, Modifiers::NONE);
            h.key(Key::Z, CTRL);
            assert!(h.editor().dirty());
        } else {
            assert!(tab.is_blank());
        }
        assert_eq!(std::fs::read(&path).unwrap(), original);
    }
}

#[test]
fn status_encoding_picker_reopens_gb18030_with_an_ascii_header() {
    use rabbit_markdown::storage::Encoding;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("乱码.md");
    let bytes = encoding_rs::GB18030.encode("中文段落").0;
    let mut data = vec![b'a'; 2 * 1024 * 1024];
    data.extend_from_slice(&bytes);
    std::fs::write(&path, &data).unwrap();
    let mut h = Harness::new("");
    h.app.open(path);
    h.drain();
    let start = std::time::Instant::now();
    while h.editor().buf.indexed() < 1. {
        assert!(start.elapsed() < Duration::from_secs(5));
        h.idle();
    }
    h.idle();
    assert!(h.editor().buf.bad_encoding());
    h.key(Key::Escape, Modifiers::NONE);
    h.click(pos2(865., 743.));
    assert_eq!(
        h.app.overlays.menu.map(|m| m.kind),
        Some(crate::app::Menu::Encoding)
    );
    h.app.apply(crate::app::Cmd::ReopenAs(Encoding::Gb18030));
    h.drain();
    assert_eq!(h.app.tab().encoding, Encoding::Gb18030);
    assert!(h.editor().buf.writable());
    assert!(h.text().ends_with("中文段落"));
    h.event(Event::Text("新".into()));
    h.app.apply(crate::app::Cmd::ReopenAs(Encoding::Utf8));
    assert_eq!(h.app.jobs.pending(), 0);
    assert!(h.editor().dirty() && h.text().starts_with('新'));
}
