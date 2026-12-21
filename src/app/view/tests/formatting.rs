use super::*;

#[test]
fn type_in_preview_switch_modes_and_preserve_source() {
    let mut h = Harness::new("# 标题\n\n正文 Rabbit 编辑\n\n下一段");
    let start = h.text().find("Rabbit").unwrap();
    h.click(h.pos(start));
    assert_eq!(h.editor().sel, Selection::at(start));
    for _ in 0..6 {
        h.key(Key::ArrowRight, Modifiers::SHIFT);
    }
    assert_eq!(h.editor().selected(), "Rabbit");
    h.key(Key::B, CTRL);
    assert!(h.text().contains("正文 **Rabbit** 编辑"));
    let sel = h.editor().sel;
    h.key(Key::Slash, CTRL);
    assert!(h.view().source);
    assert_eq!(h.editor().sel, sel);
    let copy = h.event(Event::Copy);
    assert!(
        copy.platform_output
            .commands
            .iter()
            .any(|c| matches!(c,OutputCommand::CopyText(s) if s=="Rabbit"))
    );
    h.event(Event::Paste("兔子".into()));
    assert!(h.text().contains("**兔子**"));
    h.key(Key::Slash, CTRL);
    assert!(!h.view().source);
    h.key(Key::Z, CTRL);
    assert_eq!(h.editor().selected(), "Rabbit");
    h.key(Key::Y, CTRL);
    assert!(h.text().contains("**兔子**"));
    h.key(Key::End, CTRL);
    assert_eq!(h.editor().sel.head, h.editor().buf.len());
    h.event(Event::Ime(ImeEvent::Preedit {
        text: "zhong".into(),
        active_range_chars: None,
    }));
    let before = h.text();
    h.key(Key::Enter, Modifiers::NONE);
    assert_eq!(h.text(), before);
    h.event(Event::Ime(ImeEvent::Commit("中".into())));
    assert_eq!(h.text(), before + "中");
    h.key(Key::W, CTRL);
    assert!(matches!(h.app.overlays.dialog, Some(Dialog::Dirty(_))));
    h.key(Key::Escape, Modifiers::NONE);
    assert!(h.app.overlays.dialog.is_none());
    assert!(h.editor().dirty());
}

#[test]
fn task_table_equation_diagram_and_link_actions() {
    let mut h = Harness::new(
        "- [ ] 做事\n\n| 名称 | 说明 |\n| --- | --- |\n| 甲 | 乙 |\n\n$$\nx+1\n$$\n\n```mermaid\nflowchart LR\nA-->B\n```\n\n[结束](#尾声)\n\n# 尾声\n",
    );
    h.click(h.target(|a| matches!(a, Action::Toggle(_))));
    assert!(h.text().starts_with("- [x]"));
    h.click(h.pos(h.text().find("名称").unwrap()));
    h.key(Key::Tab, Modifiers::NONE);
    assert_eq!(h.editor().selected(), "说明");
    h.key(Key::Tab, Modifiers::NONE);
    assert_eq!(h.editor().selected(), "甲");
    h.key(Key::Tab, Modifiers::SHIFT);
    assert_eq!(h.editor().selected(), "说明");
    h.key(Key::Tab, Modifiers::NONE);
    h.key(Key::Tab, Modifiers::NONE);
    h.event(Event::Text("中文".into()));
    assert!(h.text().contains("| 甲 | 中文 |"));
    h.key(Key::Tab, Modifiers::NONE);
    h.event(Event::Text("新行".into()));
    assert!(h.text().contains("新行"));
    for body in ["x+1", "flowchart"] {
        let byte = h.text().find(body).unwrap();
        h.click(h.target(|a| matches!(a,Action::Media(p,_) if *p==byte)));
        assert_eq!(h.editor().sel.head, byte);
        assert!(h.view().caret(byte).is_some());
        h.key(Key::Enter, CTRL);
        h.idle();
        assert!(h.view().caret(byte).is_none());
    }
    let link = h.target(|a| matches!(a, Action::Link(_)));
    h.pointer(link, true, CTRL);
    h.pointer(link, false, CTRL);
    assert_eq!(h.editor().sel.head, h.text().find("# 尾声").unwrap());
}

#[test]
fn pointer_selection_tools_apply_and_remove_styles_without_stealing_the_selection() {
    let source = "# 第一章\n\n这篇文章值得分享。";
    let mut h = Harness::new(source);
    let left = h.pos(source.find("文章").unwrap());
    let right = h.pos(source.find("值得").unwrap());
    h.pointer(left, true, Modifiers::NONE);
    h.event(Event::PointerMoved(right));
    assert!(h.view().tools.is_none());
    h.pointer(right, false, Modifiers::NONE);
    h.idle();
    let rect = h.view().tools.unwrap();
    assert!(rect.bottom() < left.y || rect.top() > left.y);
    h.click(rect.left_center() + vec2(21., 0.));
    assert_eq!(h.editor().selected(), "文章");
    assert_eq!(h.text(), "# 第一章\n\n这篇**文章**值得分享。");
    let r = h.view().tools.unwrap();
    h.click(r.left_center() + vec2(21., 0.));
    assert_eq!(h.text(), source);
    let r = h.view().tools.unwrap();
    h.click(r.right_center() - vec2(21., 0.));
    assert!(h.app.overlays.link.is_some());
    h.key(Key::Escape, Modifiers::NONE);
    h.app.apply(crate::app::Cmd::SelectionTools);
    h.idle();
    assert!(h.view().tools.is_none());
    h.key(Key::Slash, CTRL);
    assert!(h.view().source);
    assert!(h.editor().visual_selection().is_none());
}

#[test]
fn dragging_rendered_words_keeps_the_layout_still_and_balances_hidden_markers() {
    let original = "先 **粗体** 再 [链接](https://example.org) 完成";
    let mut h = Harness::new(original);
    let left = h.pos("先 **粗".len());
    let right = h.pos("先 **粗体** 再 [链".len());
    h.pointer(left, true, Modifiers::NONE);
    h.idle();
    assert_eq!(h.pos("先 **粗体** 再 [链".len()), right);
    h.event(Event::PointerMoved(right));
    h.idle();
    assert_eq!(h.pos("先 **粗体** 再 [链".len()), right);
    h.pointer(right, false, Modifiers::NONE);
    assert_eq!(
        h.editor().selected_markdown(false),
        "**体** 再 [链](https://example.org)"
    );
    h.event(Event::Text("改写".into()));
    assert_eq!(h.text(), "先 **粗**改写[接](https://example.org) 完成");
    h.event(Event::Text("继续".into()));
    assert_eq!(h.text(), "先 **粗**改写继续[接](https://example.org) 完成");
    h.key(Key::Z, CTRL);
    h.key(Key::Z, CTRL);
    assert_eq!(h.text(), original);
    h.event(Event::Cut);
    assert_eq!(h.text(), "先 **粗**[接](https://example.org) 完成");
    h.key(Key::Z, CTRL);
    let from = h.pos("先 ".len());
    let to = h.pos("先 **粗体".len());
    h.pointer(to, true, Modifiers::NONE);
    h.event(Event::PointerMoved(from));
    h.pointer(from, false, Modifiers::NONE);
    assert_eq!(h.editor().selected(), "粗体");
    assert_eq!(h.editor().selected_markdown(true), "**粗体**");
    h.event(Event::Paste("替代".into()));
    assert_eq!(h.text(), "先 **替代** 再 [链接](https://example.org) 完成");
    h.key(Key::Z, CTRL);
    h.key(Key::Backspace, Modifiers::NONE);
    assert_eq!(h.text(), "先  再 [链接](https://example.org) 完成");
}

#[test]
fn multi_line_drag_find_and_zoom() {
    let mut h = Harness::new("写作第一行\n中间一段话\n第三行写作\n最后一行");
    let from = h.text().find("第").unwrap();
    let to = h.text().find("行写作").unwrap();
    let pos = h.pos(to);
    h.pointer(h.pos(from), true, Modifiers::NONE);
    h.event(Event::PointerMoved(pos));
    h.pointer(pos, false, Modifiers::NONE);
    assert_eq!(h.editor().selected(), "第一行\n中间一段话\n第三");
    h.key(Key::F, CTRL);
    h.event(Event::Text("写作".into()));
    h.idle();
    assert_eq!(h.app.find.results.ranges.len(), 2);
    let hit = h.editor().sel.head;
    h.key(Key::Enter, Modifiers::NONE);
    assert_ne!(h.editor().sel.head, hit);
    let p = h.pos(h.text().find("最后").unwrap());
    h.click(p);
    assert!(!h.app.find.visible);
    assert_eq!(h.editor().sel.head, h.text().find("最后").unwrap());
    h.event(Event::Zoom(1.2));
    assert!(h.app.prefs.zoom > 100);
    h.key(Key::Num0, CTRL);
    assert_eq!(h.app.prefs.zoom, 100);
}

#[test]
fn rendered_entities_attributes_and_breaks_keep_source_positions() {
    let text = "# C# {#chapter-2}\n\n| 条目 | 描述 |\n| --- | --- |\n| 甲 | 苹果<br>香蕉 &amp; 梨 |\n\n正文 <u>下划线</u> 和 <sup>2</sup>\n\n`<br>`";
    let mut h = Harness::new(text);
    assert_eq!(h.editor().syntax.headings[0].label(), "C#");
    assert_eq!(h.editor().syntax.heading_target("chapter-2"), Some(0));
    let rows: Vec<_> = h
        .view()
        .rows
        .iter()
        .flat_map(|r| r.row.texts.iter())
        .map(|m| m.text.text())
        .collect();
    assert!(rows.contains(&"C#"), "{rows:?}");
    assert!(rows.contains(&"苹果\n香蕉 & 梨"), "{rows:?}");
    assert!(rows.contains(&"正文 下划线 和 2"), "{rows:?}");
    assert!(rows.contains(&"<br>"), "{rows:?}");
    let pos = text.find("香蕉").unwrap();
    let p = h.pos(pos);
    h.click(p);
    assert_eq!(h.editor().sel.head, pos);
    h.event(Event::Text("小".into()));
    assert!(h.text().contains("苹果<br>小香蕉"));
    h.key(Key::Z, CTRL);
    assert_eq!(h.text(), text);
    h.key(Key::Slash, CTRL);
    let line = h.view().rows[0].row.texts.first().unwrap().text.text();
    assert_eq!(line, "# C# {#chapter-2}");
}

#[test]
fn wide_tables_follow_the_editing_column_and_clickable_chevrons() {
    let line = |row: &str| {
        format!(
            "| {} |",
            (0..28)
                .map(|i| format!("{row}{i}"))
                .collect::<Vec<_>>()
                .join(" | ")
        )
    };
    let table = format!(
        "{}\n|{} \n{}\n",
        line("列"),
        " --- |".repeat(28),
        line("数据")
    );
    let mut h = Harness::new(&table);
    let right = h.target(|a| matches!(a,Action::Columns(_,n) if *n>0));
    h.click(right);
    let first = h.view().rows[0].row.grid.as_ref().unwrap().first;
    assert!(first > 0);
    let cell = format!("数据{first} ");
    h.click(h.pos(table.find(&cell).unwrap()));
    h.key(Key::Tab, Modifiers::NONE);
    assert_eq!(h.editor().selected(), format!("数据{}", first + 1));
    for n in first + 2..28 {
        h.key(Key::Tab, Modifiers::NONE);
        assert_eq!(h.editor().selected(), format!("数据{n}"));
        assert!(
            h.view().caret(h.editor().sel.head).is_some(),
            "missing cursor at {n}"
        );
        let g = h.view().rows[0].row.grid.as_ref().unwrap();
        assert!(g.first <= n && n < g.first + g.spans.len());
    }
    h.event(Event::Text("末格".into()));
    assert!(h.text().ends_with("| 末格 |\n"));
    h.key(Key::Z, CTRL);
    assert_eq!(h.text(), table);
}

#[test]
fn checkbox_and_inline_formatting_under_two_quote_markers() {
    let s = "> > 01) 清单\n> >     * [X] **检查**\n> >     * [ ] 打印";
    let mut h = Harness::new(s);
    let first = s.find("> >     *").unwrap();
    let check = h.target(|a| matches!(a, Action::Toggle(p) if *p == first));
    h.click(check);
    assert_eq!(h.text(), s.replace("[X]", "[ ]"));
    let second = h.text().rfind("> >     *").unwrap();
    let task = h.target(|a| matches!(a, Action::Toggle(p) if *p == second));
    h.click(task);
    assert!(h.text().ends_with("* [x] 打印"));
    h.key(Key::Z, CTRL);
    h.key(Key::Z, CTRL);
    assert_eq!(h.text(), s);
}

#[test]
fn menu_and_shortcut_reject_oversized_page_break_selections() {
    use crate::app::{Cmd, Menu};

    let mut h = Harness::new("");
    let limit = 16 * 1024 * 1024;
    let line = "a".repeat(127) + "\n";
    h.app.tab_mut().edit = Editor::text(line.repeat(limit / line.len()) + "b");
    h.app.tab_mut().edit.select_all();
    let selection = h.editor().sel;
    h.app
        .apply(Cmd::Menu(Menu::Insert, pos2(450., 100.), false));
    h.click_label("分页符");
    assert!(h.app.overlays.menu.is_none());
    assert_eq!(h.editor().sel, selection);
    assert!(!h.editor().dirty());
    let notice = h.app.overlays.toast.take().unwrap().text;
    assert!(notice.contains("16 MiB"));

    h.key(Key::Enter, CTRL_SHIFT);
    assert_eq!(h.editor().sel, selection);
    assert!(!h.editor().can_undo());
    assert_eq!(h.app.overlays.toast.take().unwrap().text, notice);

    h.app.tab_mut().edit.select(0, limit);
    h.key(Key::Enter, CTRL_SHIFT);
    assert!(h.editor().can_undo());
    assert!(
        h.editor()
            .buf
            .text(limit..h.editor().buf.len())
            .starts_with(rabbit_markdown::syntax::PAGE_BREAK)
    );
}

#[test]
fn format_shortcuts_follow_text_and_ime_events_in_the_same_frame() {
    let mut h = Harness::new("");
    let page_break = Event::Key {
        key: Key::Enter,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: CTRL_SHIFT,
    };
    h.send(
        Modifiers::NONE,
        vec![
            Event::Text("甲".into()),
            Event::Ime(ImeEvent::Preedit {
                text: "yi".into(),
                active_range_chars: None,
            }),
            page_break.clone(),
            Event::Ime(ImeEvent::Commit("乙".into())),
            page_break,
            Event::Text("丙".into()),
        ],
    );
    assert_eq!(h.text(), "甲乙\n<!-- pagebreak -->\n丙");
}
