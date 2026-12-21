use super::*;

#[test]
fn command_palette_search_executes_without_leaking_keys_into_editor() {
    let text = "# 一\n\n正文\n\n## 目标\n";
    let mut h = Harness::new(text);
    let shortcut = Modifiers {
        shift: true,
        ..CTRL
    };
    h.key(Key::P, shortcut);
    h.idle();
    h.event(Event::Text("mermaid".into()));
    h.idle();
    assert_eq!(h.text(), text);
    h.key(Key::Enter, Modifiers::NONE);
    assert!(h.app.overlays.commands.is_none());
    assert!(h.text().contains("```mermaid"));
    assert!(!h.text().contains("mermaidmermaid"));
    h.key(Key::Z, CTRL);
    assert_eq!(h.text(), text);
    h.key(Key::O, shortcut);
    h.idle();
    h.event(Event::Text("目标".into()));
    h.key(Key::Enter, Modifiers::NONE);
    assert_eq!(h.editor().sel.head, text.find("## 目标").unwrap());
    assert_eq!(h.text(), text);
}

#[test]
fn find_next_after_closing_and_background_regex_replace() {
    let mut h = Harness::new("标题\n甲12 甲34 甲56");
    h.key(Key::F, CTRL);
    h.event(Event::Text("甲".into()));
    h.idle();
    assert_eq!(h.editor().sel.range().start, 7);
    h.key(Key::Escape, Modifiers::NONE);
    h.key(Key::F3, Modifiers::NONE);
    assert_eq!(h.editor().sel.range().start, 13);
    h.key(Key::Escape, Modifiers::NONE);
    h.key(Key::F3, Modifiers::SHIFT);
    assert_eq!(h.editor().sel.range().start, 7);
    h.key(Key::H, CTRL);
    let r = h.view().key.unwrap().rect;
    let right = r.center().x + (r.width() - 32.).min(740.) * 0.5;
    let y = r.top() - 90. - 24.;
    h.event(Event::Text(r"甲(\d+)".into()));
    h.click(pos2(right - 226.5, y + 23.));
    h.until(|h| h.app.find.results.ranges.len() == 3);
    assert_eq!(h.editor().selected(), "甲12");
    h.click(pos2(right - 360., y + 65.));
    h.event(Event::Text("编号$1".into()));
    h.click(pos2(right - 52., y + 65.));
    h.until(|h| !h.app.find.visible);
    assert_eq!(h.text(), "标题\n编号12 编号34 编号56");
    h.key(Key::Z, CTRL);
    assert_eq!(h.text(), "标题\n甲12 甲34 甲56");
    assert!(!h.editor().can_undo());
}

#[test]
fn workspace_keyboard_selects_current_snapshot_and_returns_without_edits() {
    let mut h = Harness::new("原文 档案");
    let id = h.app.tab().id;
    let mut b = Tab::blank(2);
    b.title = "第二份.md".into();
    b.edit.insert("草稿中的森林故事");
    h.app.add_tab(b);
    h.app.switch(0);
    h.key(
        Key::F,
        Modifiers {
            shift: true,
            ..CTRL
        },
    );
    assert!(h.app.workspace.visible);
    h.idle();
    h.event(Event::Text("森林".into()));
    h.key(Key::Enter, Modifiers::NONE);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(4);
    while h.app.workspace.visible && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(10));
        h.idle();
    }
    assert!(!h.app.workspace.visible);
    assert_eq!(h.text(), "草稿中的森林故事");
    assert_eq!(h.editor().selected(), "森林");
    h.key(Key::ArrowLeft, Modifiers::ALT);
    assert_eq!(h.app.tab().id, id);
    assert_eq!(h.text(), "原文 档案");
    h.key(
        Key::E,
        Modifiers {
            shift: true,
            ..CTRL
        },
    );
    assert!(h.app.workspace.visible);
    h.key(Key::Escape, Modifiers::NONE);
    assert!(!h.app.workspace.visible);
    assert!(!h.editor().dirty());
}

#[test]
fn workspace_jump_rechecks_disk_version_and_selects_decoded_text() {
    use crate::app::workspace::{Location, Source};
    use rabbit_markdown::storage::Stamp;
    let mut h = Harness::new("返回这里");
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("测试.md");
    let write = |s: &str| {
        std::fs::write(
            &path,
            s.encode_utf16()
                .flat_map(u16::to_le_bytes)
                .collect::<Vec<_>>(),
        )
        .unwrap()
    };
    write("\u{feff}abc查找");
    let old = Stamp::read(&path).unwrap();
    let location = |stamp| Location {
        source: Source::Disk(path.clone(), stamp),
        found: Some((3..9, "查找".into())),
    };
    write("\u{feff}abc查找 编辑后");
    h.app.go_result(location(old));
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(4);
    while !h.app.loading.is_empty() && std::time::Instant::now() < deadline {
        std::thread::sleep(std::time::Duration::from_millis(5));
        h.idle();
    }
    assert_eq!(h.text(), "abc查找 编辑后");
    assert!(h.editor().sel.empty());
    assert!(
        h.app
            .overlays
            .toast
            .as_ref()
            .is_some_and(|n| n.text.contains("搜索后已变化"))
    );
    h.app.go_result(location(Stamp::read(&path).unwrap()));
    assert_eq!(h.editor().selected(), "查找");
    assert!(!h.editor().dirty());
    assert_eq!(h.app.session.tabs().len(), 2);
}
