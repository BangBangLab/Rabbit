use super::*;

#[test]
fn formula_completions_respect_selection_ime_and_source_mode() {
    let mut h = Harness::new("行内 $1+$ 的值。");
    let at = h.text().rfind('$').unwrap();
    h.app.tab_mut().edit.mov(at, false);
    h.app.tab_mut().view.caret_changed();
    for s in ["\\", "f", "r"] {
        h.event(Event::Text(s.into()));
    }
    assert!(h.view().quick.as_ref().is_some_and(quick::Quick::is_math));
    h.key(Key::Tab, Modifiers::NONE);
    assert_eq!(h.editor().selected(), "a");
    h.event(Event::Text(r"\sq".into()));
    h.key(Key::Enter, Modifiers::NONE);
    assert_eq!(h.editor().selected(), "x");
    h.event(Event::Text("81".into()));
    h.key(Key::Tab, Modifiers::NONE);
    h.key(Key::Tab, Modifiers::NONE);
    assert_eq!(h.editor().selected(), "b");
    h.event(Event::Text("3".into()));
    h.key(Key::Tab, Modifiers::SHIFT);
    assert_eq!(h.editor().selected(), r"\sqrt{81}");
    h.key(Key::Tab, Modifiers::NONE);
    h.key(Key::Tab, Modifiers::NONE);
    assert_eq!(h.text(), r"行内 $1+\frac{\sqrt{81}}{3}$ 的值。");
    h.key(Key::Slash, CTRL);
    h.event(Event::Text(r"+\".into()));
    h.event(Event::Ime(ImeEvent::Preedit {
        text: "fen".into(),
        active_range_chars: None,
    }));
    h.key(Key::Enter, Modifiers::NONE);
    assert!(!h.text().contains('\n'));
    h.event(Event::Ime(ImeEvent::Commit("分数".into())));
    h.key(Key::Tab, Modifiers::NONE);
    assert_eq!(h.editor().selected(), "a");
    h.key(Key::Z, CTRL);
    assert!(h.text().contains(r"\分数"));
    h.key(Key::Z, CTRL);
    h.key(Key::Z, CTRL);
    assert!(!h.text().contains("分数"));
}

#[test]
fn live_diagram_preview_zoom_and_source_are_editable() {
    use crate::app::art::Key as ArtKey;
    let source = "标题\n\n```mermaid\nflowchart TD\nA[开始]-->B[完成]\n```\n\n正文";
    let mut h = Harness::new(source);
    let p = h.target(|a| matches!(a, Action::Media(_, _)));
    h.pointer(p, true, CTRL);
    h.pointer(p, false, CTRL);
    h.idle();
    assert!(h.app.overlays.viewer.is_some());
    h.key(Key::Num1, Modifiers::NONE);
    let start = std::time::Instant::now();
    while !h.app.media.ready() {
        assert!(start.elapsed().as_secs() < 8);
        h.idle();
    }
    h.key(Key::Num1, Modifiers::NONE);
    assert_eq!(h.app.overlays.viewer.as_ref().unwrap().scale, Some(1.));
    h.key(Key::Equals, CTRL);
    assert_eq!(h.app.overlays.viewer.as_ref().unwrap().scale, Some(1.25));
    h.event(Event::Text("不应写入".into()));
    assert_eq!(h.text(), source);
    h.key(Key::Escape, Modifiers::NONE);
    assert!(h.app.overlays.viewer.is_none());
    h.click(h.target(|a| matches!(a, Action::Media(_, _))));
    assert!(h.view().caret(source.find("flowchart").unwrap()).is_some());
    let preview = h.target(|a| matches!(a, Action::Enlarge(..)));
    assert!(preview.y > h.pos(source.find("完成").unwrap()).y);
    h.click(h.pos(source.find("开始").unwrap()));
    h.event(Event::Text("现在".into()));
    let key = h
        .view()
        .rows
        .iter()
        .flat_map(|p| p.row.targets.iter())
        .find_map(|t| match &t.action {
            Action::Enlarge(key, _) => Some(key),
            _ => None,
        })
        .unwrap();
    assert!(matches!(key.as_ref(),ArtKey::Diagram(s,_) if s.contains("现在开始")));
    let png = key.png().unwrap();
    assert!(
        rabbit_markdown::media::embedded_markup(&png)
            .unwrap()
            .contains("现在开始")
    );
    let svg = String::from_utf8(key.svg().unwrap()).unwrap();
    assert!(svg.contains("<svg") && svg.contains("<path") && !svg.contains("<script"));
    h.key(Key::Z, CTRL);
    assert_eq!(h.text(), source);
}

#[test]
fn template_dialog_takes_input_without_leaking_it_into_text() {
    let mut h = Harness::new("- 草稿\n- 修订\n- 发布");
    let shift = Modifiers {
        shift: true,
        ..CTRL
    };
    h.key(Key::A, CTRL);
    h.key(Key::G, shift);
    h.idle();
    assert!(h.app.overlays.gallery.is_some());
    h.until(|h| h.app.media.ready());
    h.key(Key::Enter, CTRL);
    assert!(h.app.overlays.gallery.is_none());
    assert!(h.text().starts_with("```mermaid\nflowchart LR"));
    assert!(h.text().contains("N0[\"草稿\"]") && h.text().contains("N1 --> N2[\"发布\"]"));
    h.key(Key::Z, CTRL);
    assert_eq!(h.text(), "- 草稿\n- 修订\n- 发布");
    h.key(Key::End, CTRL);
    let before = h.text();
    h.key(Key::I, shift);
    h.idle();
    h.key(Key::A, CTRL);
    h.event(Event::Text("x^4 + 1".into()));
    h.idle();
    assert_eq!(h.text(), before);
    h.until(|h| h.app.media.ready());
    h.key(Key::Enter, CTRL);
    assert_eq!(h.text(), before.clone() + "\n$$\nx^4 + 1\n$$\n");
    h.key(Key::Z, CTRL);
    assert_eq!(h.text(), before);
    h.key(Key::I, shift);
    h.key(Key::Escape, Modifiers::NONE);
    assert!(h.app.overlays.gallery.is_none());
    assert_eq!(h.text(), before);
}

#[test]
fn slash_insertion_is_local_undoable_and_ignores_code() {
    let mut h = Harness::new("");
    h.event(Event::Text("/".into()));
    assert!(h.view().quick.is_some());
    h.event(Event::Ime(ImeEvent::Commit("表格".into())));
    assert!(h.view().quick.is_some());
    h.key(Key::Enter, Modifiers::NONE);
    assert_eq!(h.editor().selected(), "项目");
    assert!(h.editor().in_table());
    h.key(Key::Z, CTRL);
    assert_eq!(h.text(), "/表格");
    h.key(Key::A, CTRL);
    h.key(Key::Backspace, Modifiers::NONE);
    h.event(Event::Text("/".into()));
    h.event(Event::Text("tmp".into()));
    h.event(Event::Text("/".into()));
    h.event(Event::Text("a".into()));
    h.key(Key::Enter, Modifiers::NONE);
    assert_eq!(h.text(), "/tmp/a\n");
    h.event(Event::Text("/".into()));
    h.key(Key::Escape, Modifiers::NONE);
    assert_eq!(h.text(), "/tmp/a\n/");
    assert!(h.view().quick.is_none());
    h.key(Key::Enter, Modifiers::NONE);
    h.event(Event::Text("/".into()));
    h.key(Key::ArrowDown, Modifiers::NONE);
    h.key(Key::Enter, Modifiers::NONE);
    assert!(h.text().ends_with("## 小节标题"));
    assert_eq!(h.editor().selected(), "小节标题");
    let mut h = Harness::new("```rust\n\n```");
    h.click(h.pos(8));
    h.event(Event::Text("/".into()));
    assert!(h.view().quick.is_none());
    let mut h = Harness::new("");
    h.key(Key::Slash, CTRL);
    h.event(Event::Text("/".into()));
    assert!(h.view().quick.is_none());
}

#[test]
fn slash_mouse_and_bilingual_filtering() {
    let mut h = Harness::new("");
    h.event(Event::Text("/".into()));
    let menu = h.view().quick.as_ref().unwrap().rect;
    h.click(menu.left_top() + vec2(100., 35. + 2. * 35. + 16.));
    assert_eq!(h.text(), "- [ ] 待办事项");
    assert_eq!(h.editor().selected(), "待办事项");
    for (q, cue) in [
        ("gongshi", "\\frac{a}{b}"),
        ("rust", "```rust"),
        ("mermaid", "flowchart LR"),
        ("biaoge", "| 项目 |"),
    ] {
        let mut h = Harness::new("");
        h.event(Event::Text("/".into()));
        for c in q.chars() {
            h.event(Event::Text(c.to_string()));
        }
        h.key(Key::Enter, Modifiers::NONE);
        assert!(h.text().contains(cue), "{} {}", q, h.text());
    }
}

#[test]
fn paste_is_one_undo_step_and_does_not_match_inline_commands() {
    let mut h = Harness::new("");
    h.event(Event::Text("abc".into()));
    h.event(Event::Paste("甲乙".into()));
    h.event(Event::Text("末尾".into()));
    h.key(Key::Z, CTRL);
    assert_eq!(h.text(), "abc甲乙");
    h.key(Key::Z, CTRL);
    assert_eq!(h.text(), "abc");
    h.key(Key::Enter, Modifiers::NONE);
    h.event(Event::Paste("/".into()));
    assert!(h.view().quick.is_none());
    h.app.prefs.slash = false;
    h.key(Key::Enter, Modifiers::NONE);
    h.event(Event::Text("/".into()));
    assert!(h.view().quick.is_none());
    let mut h = Harness::new("");
    h.app.tab_mut().edit.newline = "\r\n";
    h.event(Event::Text("/".into()));
    h.event(Event::Text("math".into()));
    h.key(Key::Enter, Modifiers::NONE);
    assert_eq!(h.text(), "$$\r\n\\frac{a}{b}\r\n$$");
    assert_eq!(h.editor().selected(), "\\frac{a}{b}");
}

#[test]
fn link_dialog_handles_paste_section_selection_remove_and_cancel() {
    let original = "# 文稿\n## 测试\n## 测试\n\n阅读资料";
    let mut h = Harness::new(original);
    let start = original.find("资料").unwrap();
    h.app.tab_mut().edit.select(start, original.len());
    h.key(Key::K, CTRL);
    h.idle();
    assert!(h.app.overlays.link.is_some());
    h.event(Event::Paste("https://example.org/兔".into()));
    assert_eq!(h.text(), original);
    h.key(Key::Enter, Modifiers::NONE);
    assert!(h.app.overlays.link.is_none());
    let linked = "# 文稿\n## 测试\n## 测试\n\n阅读[资料](https://example.org/兔)";
    assert_eq!(h.text(), linked);
    h.key(Key::K, CTRL);
    h.event(Event::Text("#测试".into()));
    h.key(Key::ArrowDown, Modifiers::NONE);
    h.key(Key::ArrowDown, Modifiers::NONE);
    h.key(Key::Enter, Modifiers::NONE);
    let section = "# 文稿\n## 测试\n## 测试\n\n阅读[资料](#测试-1)";
    assert_eq!(h.text(), section);
    h.key(Key::K, CTRL);
    h.event(Event::Text("不写入".into()));
    h.key(Key::Escape, Modifiers::NONE);
    assert!(h.app.overlays.link.is_none());
    assert_eq!(h.text(), section);
    h.key(Key::K, CTRL);
    h.key(Key::Delete, Modifiers::ALT);
    assert_eq!(h.text(), original);
    h.key(Key::Z, CTRL);
    assert_eq!(h.text(), section);
    h.key(Key::Z, CTRL);
    assert_eq!(h.text(), linked);
    h.key(Key::Z, CTRL);
    assert_eq!(h.text(), original);
    assert!(!h.editor().dirty());
}

#[test]
fn language_picker_works_from_the_code_header_and_both_editor_modes() {
    for source in [false, true] {
        let original = "前言\n\n```rust\nfn main() {}\n```\n";
        let mut h = Harness::new(original);
        if source {
            h.key(Key::Slash, CTRL);
            h.app
                .tab_mut()
                .edit
                .mov(original.find("main").unwrap(), false);
            h.key(Key::L, CTRL_SHIFT);
        } else {
            let language = h.target(|a| matches!(a, Action::Language(_)));
            h.click(language);
        }
        h.idle();
        assert!(h.app.overlays.commands.is_some());
        h.event(Event::Text("js".into()));
        h.idle();
        h.key(Key::Enter, Modifiers::NONE);
        assert_eq!(h.text(), original.replace("rust", "javascript"));
        assert!(h.app.overlays.commands.is_none());
        h.key(Key::L, CTRL_SHIFT);
        h.idle();
        h.event(Event::Text("python".into()));
        h.key(Key::Escape, Modifiers::NONE);
        assert_eq!(h.text(), original.replace("rust", "javascript"));
        let pos = h.text().find('}').unwrap();
        h.app.tab_mut().edit.mov(pos, false);
        h.key(Key::Enter, Modifiers::NONE);
        assert!(h.text().contains("{\n  \n}"), "{}", h.text());
        h.key(Key::Backspace, Modifiers::NONE);
        assert!(h.text().contains("{\n\n}"));
        h.key(Key::Tab, Modifiers::NONE);
        assert!(h.text().contains("{\n  \n}"));
        h.key(Key::Enter, Modifiers::SHIFT);
        assert!(h.text().contains("{\n  \n\n}"));
        for _ in 0..5 {
            h.key(Key::Z, CTRL);
        }
        assert_eq!(h.text(), original);
    }
}

#[test]
fn default_editor_dialog_can_be_unchecked_or_dismissed_before_confirming() {
    use crate::app::Cmd;
    let mut h = Harness::new("原稿");
    h.size = vec2(640., 420.);
    h.app.apply(Cmd::DefaultEditor);
    h.idle();
    assert!(matches!(
        h.app.overlays.dialog,
        Some(Dialog::DefaultEditor(true))
    ));
    h.click_label("将 Rabbit 设为默认 Markdown 编辑器");
    assert!(matches!(
        h.app.overlays.dialog,
        Some(Dialog::DefaultEditor(false))
    ));
    h.click_label("完成");
    assert!(h.app.overlays.dialog.is_none());
    assert!(h.app.prefs.default_editor_prompt_seen);
    h.app.apply(Cmd::DefaultEditor);
    h.idle();
    h.click_label("取消");
    assert!(h.app.overlays.dialog.is_none());
    h.app.apply(Cmd::DefaultEditor);
    h.idle();
    h.key(Key::Escape, Modifiers::NONE);
    assert!(h.app.overlays.dialog.is_none());
    assert_eq!(h.text(), "原稿");
}

#[test]
fn standard_dialog_suspends_a_command_picker_until_dismissed() {
    use crate::app::{Cmd, overlays::Modal};
    let mut h = Harness::new("保留正文");
    h.app.apply(Cmd::Commands(false));
    h.idle();
    h.app.apply(Cmd::Help);
    h.idle();
    assert!(matches!(h.app.overlays.modal(false), Some(Modal::Dialog)));
    h.event(Event::Text("输入".into()));
    h.key(Key::Escape, Modifiers::NONE);
    h.idle();
    assert!(matches!(h.app.overlays.modal(false), Some(Modal::Commands)));
    h.key(Key::Escape, Modifiers::NONE);
    h.idle();
    assert!(h.app.overlays.modal(false).is_none());
    assert_eq!(h.text(), "保留正文");
}

#[test]
fn closing_the_active_tab_dismisses_its_preview_even_if_the_index_is_reused() {
    let mut h = Harness::new("```mermaid\nflowchart TD\nA-->B\n```");
    let p = h.target(|a| matches!(a, Action::Media(_, _)));
    h.pointer(p, true, CTRL);
    h.pointer(p, false, CTRL);
    h.idle();
    assert!(h.app.overlays.viewer.is_some());
    let original = h.app.tab().id;
    h.app.discard(0);
    assert_ne!(h.app.tab().id, original);
    assert!(h.app.overlays.viewer.is_none());
}

#[test]
fn preview_input_cannot_leak_into_a_reloaded_document() {
    use crate::app::jobs::{Completion, Message};
    let mut h = Harness::new("```mermaid\nflowchart TD\nA-->B\n```");
    let p = h.target(|a| matches!(a, Action::Media(_, _)));
    h.pointer(p, true, CTRL);
    h.pointer(p, false, CTRL);
    h.idle();
    assert!(h.app.overlays.viewer.is_some());

    let mut new = Tab::blank(2);
    new.edit = Editor::text("更新后的正文");
    let path = std::path::PathBuf::from("更新.md");
    h.app.tab_mut().file = Some(path.clone());
    new.file = Some(path.clone());
    let done = Completion::Reloaded {
        id: h.app.tab().id,
        revision: h.editor().revision,
        path,
        result: Ok(Box::new(new)),
    };
    h.app.jobs.simulate_file_start();
    h.app.jobs.sender().send(Message::Done(done)).unwrap();
    h.event(Event::Text("1".into()));
    assert!(h.app.overlays.viewer.is_none());
    assert_eq!(h.text(), "更新后的正文");
    h.event(Event::Text("2".into()));
    assert!(h.text().contains('2'));
}
