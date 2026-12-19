use super::*;

#[test]
fn shifted_slash_and_question_mark_toggle_split_without_changing_text() {
    let original = "读完了？";
    let mut h = Harness::new(original);
    h.key(Key::Questionmark, CTRL_SHIFT);
    assert!(h.app.tab().split.is_some());
    h.key(Key::F6, Modifiers::NONE);
    assert!(h.view().source);
    h.key(Key::Slash, CTRL_SHIFT);
    assert!(h.app.tab().split.is_none() && h.view().source);
    h.key(Key::Questionmark, CTRL_SHIFT);
    h.key(Key::Questionmark, CTRL_SHIFT);
    assert!(h.app.tab().split.is_none());
    assert_eq!(h.text(), original);
}

#[test]
fn a_caret_inside_a_collapsed_formula_is_not_a_selection() {
    let original = "开头\n\n$$\nx+1\n$$\n\n结尾";
    let mut h = Harness::new(original);
    h.key(Key::Slash, CTRL);
    h.key(Key::Slash, CTRL_SHIFT);
    let x = original.find('x').unwrap();
    h.click(h.pos(x));
    h.until(|h| h.app.media.ready());
    h.idle();
    let figure = h.other().rows.iter().find(|r| r.row.has(x)).unwrap();
    let hit = figure
        .row
        .targets
        .iter()
        .find(|t| matches!(t.action, Action::Media(..)))
        .unwrap()
        .rect
        .translate(figure.origin.to_vec2());
    let fills = |h: &mut Harness| {
        let frame = h.send(Modifiers::NONE, vec![]);
        frame
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                Shape::Rect(r)
                    if r.fill == Palette::new(false).selection && r.rect.intersects(hit) =>
                {
                    Some(r.rect)
                }
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    assert!(h.editor().sel.empty());
    assert!(fills(&mut h).is_empty());
    h.key(Key::ArrowRight, Modifiers::SHIFT);
    assert_eq!(h.editor().selected(), "x");
    assert_eq!(fills(&mut h), vec![hit]);
}

#[test]
fn folding_while_source_has_focus_keeps_both_panes_distinct() {
    let mut h = Harness::new("# 章\n内容\n## 后续\n第二段");
    h.key(Key::Slash, CTRL);
    h.key(Key::Slash, CTRL_SHIFT);
    assert!(h.view().source);
    h.key(Key::OpenBracket, CTRL_SHIFT);
    assert!(!h.view().source && h.other().source);
    assert_eq!(h.editor().navigation.fold_count(), 1);
    h.key(Key::CloseBracket, CTRL_SHIFT);
    assert_eq!(h.editor().navigation.fold_count(), 0);
}

#[test]
fn split_mouse_and_keyboard_edit_the_same_buffer_once() {
    let original = "# 分栏编辑\n\n先写这句话。\n\n- [ ] 任务框\n\n$$\nx^2+1\n$$\n";
    let mut h = Harness::new(original);
    h.key(Key::Slash, CTRL_SHIFT);
    assert!(h.other().source && !h.view().source);
    let x = original.find('x').unwrap();
    let p = h.other().caret(x).unwrap().center();
    h.click(p);
    assert!(h.view().source);
    assert_eq!(h.editor().sel.head, x);
    h.event(Event::Text("2".into()));
    assert!(h.text().contains("2x^2+1"), "{}", h.text());
    h.until(|h| h.app.media.ready());
    assert!(h.other().rows.iter().any(|r| {
        r.row.has(x)
            && r.row
                .targets
                .iter()
                .any(|t| matches!(t.action, Action::Media(_, _)))
    }));
    let at = original.find("这句话").unwrap();
    let p = h.other().caret(at).unwrap().center();
    h.click(p);
    assert!(!h.view().source);
    assert_eq!(h.editor().sel.head, at);
    h.event(Event::Ime(ImeEvent::Commit("好".into())));
    assert!(h.text().contains("先写好这句话。"));
    h.click(h.target(|a| matches!(a, Action::Toggle(_))));
    assert!(h.text().contains("- [x] 任务框"));
    h.key(Key::F6, Modifiers::NONE);
    assert!(h.view().source);
    h.key(Key::Z, CTRL);
    h.key(Key::Z, CTRL);
    h.key(Key::Slash, CTRL);
    assert!(!h.view().source);
    h.key(Key::Z, CTRL);
    assert_eq!(h.text(), original);
    h.key(Key::Slash, CTRL_SHIFT);
    assert!(h.app.tab().split.is_none());
    assert!(!h.view().source);
}

#[test]
fn split_sync_scroll_to_source_bytes_and_resize_on_small_screens() {
    let mut s = String::new();
    for n in 0..100 {
        s.push_str(&format!("# 第 {n} 章\n\n长段落。{}\n\n$$\nx_{n}^2 + 2 = 4\n$$\n\n```mermaid\nflowchart LR\nA --> B\n```\n\n", "中文测试 **文字** 和 ABC。".repeat(8)));
    }
    let mut h = Harness::new(&s);
    h.key(Key::Slash, CTRL);
    h.key(Key::Slash, CTRL_SHIFT);
    h.until(|h| h.app.media.ready());
    let at = s.find("第 52 章").unwrap();
    let tab = h.app.tab_mut();
    tab.view.navigate(&mut tab.edit, at);
    h.idle();
    assert!(h.view().caret(at).is_some() && h.other().caret(at).is_some());
    let initial = h.view().anchor;
    for _ in 0..20 {
        h.wheel(pos2(870., 382.), -40., Modifiers::NONE);
    }
    h.idle();
    assert!(h.view().source, "scrolling should keep keyboard focus");
    assert!(h.view().anchor > initial);
    let item = h.other().item(pos2(790., 297.)).unwrap();
    assert!(
        h.view().rows.iter().any(|r| r.row.has(item.row.start)),
        "source={} target={}",
        h.view().anchor,
        item.row.start
    );
    h.key(Key::End, CTRL);
    h.idle();
    assert!(h.view().rows.last().unwrap().row.last);
    assert!(h.other().rows.last().unwrap().row.last);
    h.key(Key::Home, CTRL);
    let divider = pos2(654., 405.);
    h.pointer(divider, true, Modifiers::NONE);
    h.event(Event::PointerMoved(pos2(731., 405.)));
    h.pointer(pos2(731., 405.), false, Modifiers::NONE);
    h.idle();
    assert!(h.view().key.unwrap().rect.right() > 685.);
    h.size = vec2(640., 420.);
    h.idle();
    h.key(Key::End, CTRL);
    h.event(Event::Text("收尾".into()));
    assert!(h.view().rows.len() < 70 && h.other().rows.len() < 70);
    assert_eq!(h.text(), s + "收尾");
}
