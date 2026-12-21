use super::*;
use crate::app::{Cmd, jobs::Message};
use rabbit_markdown::storage::Stamp;
use std::fs;

const ALT: Modifiers = Modifiers {
    alt: true,
    ..Modifiers::NONE
};

fn ready(h: &Harness) -> bool {
    matches!(&h.app.overlays.dialog,Some(Dialog::Review(panel)) if panel.reviewing())
}

fn compare(h: &mut Harness) {
    h.key(Key::D, Modifiers { alt: true, ..CTRL });
    h.until(ready);
    h.idle();
}

#[test]
fn compare_changes_explicitly_choose_merge_undo_and_save() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("本周安排.md");
    let old = "说明\n\n时间是周一\n\n地点在二楼\n\n结束";
    let local = "说明\n\n时间是周二\n\n地点在二楼\n\n本地追加";
    let disk = "磁盘新增说明\n\n时间是周三\n\n地点在二楼\n\n结束";
    let expected = "磁盘新增说明\n\n时间是周二\n\n时间是周三\n\n地点在二楼\n\n本地追加";
    fs::write(&path, old).unwrap();
    let mut h = Harness::new("");
    h.app.open(path.clone());
    h.drain();
    let before = h.app.tab().stamp;
    h.app.tab_mut().edit.replace(0..old.len(), local);
    fs::write(&path, disk).unwrap();
    let new_stamp = Stamp::read(&path);
    let id = h.app.tab().id;
    h.app
        .jobs
        .sender()
        .send(Message::Disk {
            id,
            path: path.clone(),
            expected: before,
            stamp: new_stamp,
        })
        .unwrap();
    h.idle();
    h.key(Key::S, CTRL);
    h.until(ready);
    h.event(Event::Text("不会修改文稿".into()));
    h.key(Key::Enter, CTRL);
    assert!(ready(&h));
    assert_eq!(h.text(), local);
    h.key(Key::Num3, ALT);
    h.key(Key::Enter, CTRL);
    h.until(|h| h.app.overlays.dialog.is_none());
    assert_eq!(h.text(), expected);
    assert_eq!(fs::read_to_string(&path).unwrap(), disk);
    assert!(h.editor().dirty());
    assert_eq!(h.app.tab().stamp, new_stamp);
    h.app
        .jobs
        .sender()
        .send(Message::Disk {
            id,
            path: path.clone(),
            expected: before,
            stamp: before,
        })
        .unwrap();
    h.idle();
    assert!(h.app.tab().external.is_none());
    h.key(Key::Z, CTRL);
    assert_eq!(h.text(), local);
    h.key(Key::Y, CTRL);
    assert_eq!(h.text(), expected);
    h.key(Key::S, CTRL);
    h.drain();
    assert_eq!(fs::read_to_string(path).unwrap(), expected);
    assert!(!h.editor().dirty());
}

#[test]
fn review_cannot_apply_after_another_external_change_or_a_local_edit() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("同步.md");
    fs::write(&path, "原文").unwrap();
    let mut h = Harness::new("");
    h.app.open(path.clone());
    h.drain();
    fs::write(&path, "新文稿").unwrap();
    compare(&mut h);
    fs::write(&path, "又一次发生变化").unwrap();
    h.key(Key::Enter, CTRL);
    h.until(ready);
    assert_eq!(h.text(), "原文");
    h.key(Key::Escape, Modifiers::NONE);
    assert!(h.app.overlays.dialog.is_none());
    compare(&mut h);
    h.app.tab_mut().edit.insert("输入");
    h.idle();
    assert!(h.app.overlays.dialog.is_none());
    assert_eq!(h.text(), "输入原文");
    assert_eq!(fs::read_to_string(path).unwrap(), "又一次发生变化");
}

#[test]
fn manual_merge_in_small_window_preserves_line_endings_and_can_be_cancelled() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("计划.md");
    fs::write(&path, "没有选择\r\n结尾").unwrap();
    let mut h = Harness::new("");
    h.size = vec2(640., 420.);
    h.app.open(path.clone());
    h.drain();
    h.app.tab_mut().edit.replace(0.."没有选择".len(), "我们");
    fs::write(&path, "你们\r\n结尾").unwrap();
    compare(&mut h);
    h.key(Key::Escape, Modifiers::NONE);
    assert!(h.app.overlays.dialog.is_none());
    assert_eq!(h.text(), "我们\r\n结尾");
    h.app.apply(Cmd::Compare);
    h.until(ready);
    h.idle();
    h.key(Key::Num4, ALT);
    h.key(Key::A, CTRL);
    h.event(Event::Paste("大家一起\n".into()));
    h.key(Key::Enter, CTRL);
    h.until(|h| h.app.overlays.dialog.is_none());
    assert_eq!(h.text(), "大家一起\r\n结尾");
    assert_eq!(fs::read_to_string(path).unwrap(), "你们\r\n结尾");
}

#[test]
fn clean_reload_through_comparison_retains_an_undo_step() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("资料.md");
    fs::write(&path, "正文").unwrap();
    let mut h = Harness::new("");
    h.app.open(path.clone());
    h.drain();
    fs::write(&path, "更新后的正文").unwrap();
    compare(&mut h);
    h.key(Key::Enter, CTRL);
    h.until(|h| h.app.overlays.dialog.is_none());
    assert_eq!(h.text(), "更新后的正文");
    assert!(!h.editor().dirty());
    h.key(Key::Z, CTRL);
    assert_eq!(h.text(), "正文");
    assert!(h.editor().dirty());
}
