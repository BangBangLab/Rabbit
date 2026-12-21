use super::*;

#[test]
fn outline_drag_moves_a_subtree_and_can_be_cancelled() {
    let first = "# 甲\n\n## 子节\n\n写字";
    let second = "# 乙\n\n读书";
    let original = format!("{first}\n\n{second}");
    let moved = format!("{second}\n\n{first}");
    let mut h = Harness::new(&original);
    let start = pos2(107., 275.);
    let finish = pos2(107., 347.);
    let press = |h: &mut Harness| {
        h.pointer(start, true, Modifiers::NONE);
        h.event(Event::PointerMoved(pos2(start.x, start.y + 17.)));
        h.event(Event::PointerMoved(finish));
        assert!(h.app.tab().outline_drag.is_some());
    };
    press(&mut h);
    h.key(Key::Escape, Modifiers::NONE);
    h.pointer(finish, false, Modifiers::NONE);
    assert_eq!(h.text(), original);
    press(&mut h);
    h.pointer(pos2(947., 332.), false, Modifiers::NONE);
    assert_eq!(h.text(), original);
    assert!(!h.editor().dirty());
    press(&mut h);
    h.pointer(finish, false, Modifiers::NONE);
    assert_eq!(h.text(), moved);
    assert_eq!(h.editor().sel.head, second.len() + 2);
    h.key(Key::Z, CTRL);
    assert_eq!(h.text(), original);
    let chord = Modifiers {
        alt: true,
        shift: true,
        ..Modifiers::NONE
    };
    h.key(Key::ArrowDown, chord);
    assert_eq!(h.text(), moved);
    h.key(Key::ArrowUp, chord);
    assert_eq!(h.text(), original);
    h.key(Key::ArrowRight, chord);
    assert!(h.text().starts_with("## 甲\n\n### 子节"));
    h.key(Key::ArrowLeft, chord);
    assert_eq!(h.text(), original);
    press(&mut h);
    h.app
        .tab_mut()
        .edit
        .replace(original.len()..original.len(), "。");
    h.pointer(finish, false, Modifiers::NONE);
    assert_eq!(h.text(), format!("{original}。"));
    assert!(h.app.tab().outline_drag.is_none());
}

#[test]
fn folding_history_and_source_mode_share_one_document() {
    let text = format!(
        "# 目录\n\n## 一\n\n目标内容\n\n### 小节\n{}\n## 二\n{}\n## 三\n{}",
        "内容\n".repeat(50),
        "正文\n".repeat(60),
        "尾声\n".repeat(60)
    );
    let mut h = Harness::new(&text);
    let first = text.find("## 一").unwrap();
    let second = text.find("## 二").unwrap();
    let target = text.find("目标内容").unwrap();
    let point = h.target(|a| matches!(a,Action::Fold(at) if *at==first));
    h.click(point);
    assert!(h.editor().navigation.folded(target).is_some());
    assert!(h.view().rows.iter().any(|p| p.row.start == second));
    assert!(!h.view().rows.iter().any(|p| p.row.start == target));
    assert_eq!(h.text(), text);
    h.key(Key::Slash, CTRL);
    assert!(h.view().rows.iter().any(|p| p.row.start == target));
    h.key(Key::Slash, CTRL);
    assert!(!h.view().rows.iter().any(|p| p.row.start == target));
    h.app.apply(crate::app::Cmd::Jump(second));
    h.idle();
    h.idle();
    assert_eq!(h.view().anchor, second);
    assert_eq!(h.app.tab().outline_active, 3);
    h.key(Key::ArrowLeft, Modifiers::ALT);
    assert_eq!(h.view().anchor, 0);
    h.key(Key::ArrowRight, Modifiers::ALT);
    assert_eq!(h.view().anchor, second);
    h.key(Key::F, CTRL);
    h.event(Event::Text("目标内容".into()));
    h.idle();
    assert_eq!(h.editor().selected(), "目标内容");
    assert!(h.editor().navigation.folded(target).is_none());
    h.key(Key::Escape, Modifiers::NONE);
    h.key(Key::ArrowLeft, Modifiers::ALT);
    assert_eq!(h.view().anchor, second);
    h.key(
        Key::OpenBracket,
        Modifiers {
            shift: true,
            ..CTRL
        },
    );
    assert_eq!(h.editor().navigation.fold_count(), 1);
    h.key(
        Key::CloseBracket,
        Modifiers {
            shift: true,
            ..CTRL
        },
    );
    assert_eq!(h.editor().navigation.fold_count(), 0);
    assert!(!h.editor().dirty());
    assert_eq!(h.text(), text);
}

#[test]
fn relative_link_keeps_dirty_target_and_cross_tab_history() {
    let dir = tempfile::tempdir().unwrap();
    let a = dir.path().join("目录.md");
    let b = dir.path().join("笔记 甲.md");
    std::fs::write(&a, "# 目录\n[查看笔记](笔记%20甲.md#第二节)").unwrap();
    std::fs::write(&b, "# 标题\n正文\n\n## 第二节\n末尾").unwrap();
    let mut h = Harness::new("");
    h.app.open(a.clone());
    h.drain();
    let visit = |h: &mut Harness| {
        let p = h.target(|a| matches!(a, Action::Link(_)));
        h.pointer(p, true, CTRL);
        h.pointer(p, false, CTRL);
        h.drain();
        h.idle();
    };
    visit(&mut h);
    assert_eq!(h.app.tab().file.as_ref(), Some(&b));
    assert_eq!(h.editor().current().text, "## 第二节");
    h.key(Key::End, CTRL);
    h.event(Event::Text("未保存".into()));
    h.key(Key::ArrowLeft, Modifiers::ALT);
    assert_eq!(h.app.tab().file.as_ref(), Some(&a));
    h.key(Key::ArrowRight, Modifiers::ALT);
    assert!(h.text().ends_with("未保存"));
    h.key(Key::ArrowLeft, Modifiers::ALT);
    visit(&mut h);
    assert!(h.text().ends_with("未保存"));
    assert_eq!(h.editor().current().text, "## 第二节");
    assert_eq!(h.app.session.tabs().len(), 2);
    assert!(!std::fs::read_to_string(&b).unwrap().contains("未保存"));
}

#[test]
fn contents_card_tracks_titles_and_opens_the_right_duplicate() {
    let original =
        "# 开始\n\n[ToC]\n\n## 记录\n\n内容\n\n## 记录\n\n```markdown\n[TOC]\n# 示例\n```\n";
    let mut h = Harness::new(original);
    let targets = |h: &Harness| {
        h.view()
            .rows
            .iter()
            .flat_map(|row| &row.row.targets)
            .filter_map(|target| match target.action {
                Action::Chapter(p) => Some(p),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    let first = original.find("##").unwrap();
    let second = original.rfind("##").unwrap();
    assert_eq!(targets(&h), [0, first, second]);
    h.click(h.target(|a| matches!(a,Action::Chapter(p) if *p==second)));
    assert_eq!(h.editor().sel.head, second);
    h.key(Key::ArrowLeft, Modifiers::ALT);
    assert_eq!(h.editor().sel.head, 0);
    assert_eq!(targets(&h), [0, first, second]);
    h.click(h.target(|a| matches!(a, Action::Contents)));
    assert!(h.app.overlays.commands.is_some());
    h.key(Key::Escape, Modifiers::NONE);
    let marker = original.find("[ToC]").unwrap();
    h.click(h.target(|a| matches!(a, Action::Edit(at) if *at == marker)));
    assert_eq!(h.editor().sel.head, marker);
    assert!(targets(&h).is_empty());
    h.key(Key::Slash, CTRL);
    assert!(h.view().source && targets(&h).is_empty());
    h.click(h.pos(first));
    h.key(Key::Delete, Modifiers::NONE);
    h.key(Key::Delete, Modifiers::NONE);
    h.key(Key::Slash, CTRL);
    assert!(!h.view().source);
    assert_eq!(targets(&h), [0, second - 2]);
    h.key(Key::Z, CTRL);
    if h.text() != original {
        h.key(Key::Z, CTRL);
    }
    assert_eq!(h.text(), original);
    assert_eq!(targets(&h), [0, first, second]);
}

#[test]
fn contents_slash_and_full_heading_search() {
    let titles = (1..=12)
        .map(|i| format!("\n## 记录 {i}\n"))
        .collect::<String>();
    let mut h = Harness::new(&titles);
    h.event(Event::Text("/".into()));
    h.event(Event::Ime(ImeEvent::Commit("目录".into())));
    h.key(Key::Enter, Modifiers::NONE);
    assert!(h.text().starts_with("[TOC]\n"));
    h.key(Key::Z, CTRL);
    assert!(h.text().starts_with("/目录\n"));
    h.key(Key::Y, CTRL);
    assert!(h.text().starts_with("[TOC]\n"));
    let all = h
        .view()
        .rows
        .iter()
        .flat_map(|row| &row.row.targets)
        .filter(|t| matches!(t.action, Action::Chapter(_)))
        .count();
    assert_eq!(all, 8);
    h.click(h.target(|a| matches!(a, Action::Contents)));
    h.idle();
    h.event(Event::Text("12".into()));
    h.key(Key::Enter, Modifiers::NONE);
    assert!(h.app.overlays.commands.is_none());
    assert_eq!(h.editor().sel.head, h.text().rfind("##").unwrap());
}
