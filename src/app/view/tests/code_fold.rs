use super::*;
use crate::app::layout::Paint;

fn arrow(h: &Harness, start: usize) -> Pos2 {
    h.target(|a| matches!(a,Action::FoldCode(p) if *p == start))
}

fn icon_is(h: &Harness, start: usize, expected: &str) -> bool {
    h.view().rows.iter().any(|p| {
        p.row.start == start
            && p.row
                .paint
                .iter()
                .any(|paint| matches!(paint, Paint::Icon(_, glyph, _, _) if *glyph == expected))
    })
}

#[test]
fn code_arrow_only_toggles_the_body_and_keeps_copy_and_language_available() {
    for newline in ["\n", "\r\n"] {
        let text = "前言\n\n~~~rust\nlet 中文 = 7;\n~~~\n后记".replace('\n', newline);
        let start = text.find("~~~").unwrap();
        let inside = text.find("let").unwrap();
        let after = text.find("后记").unwrap();
        let mut h = Harness::new(&text);
        let language = h.target(|a| matches!(a, Action::Language(_)));
        let toggle = arrow(&h, start);
        assert!(language.x < toggle.x);
        assert!(icon_is(&h, start, ph::CARET_DOWN));
        h.click(toggle);
        assert!(icon_is(&h, start, ph::CARET_RIGHT));
        assert!(h.app.overlays.commands.is_none());
        assert!(!h.view().rows.iter().any(|p| p.row.start == inside));
        assert!(h.view().rows.iter().any(|p| p.row.start == after));
        let range = h
            .view()
            .rows
            .iter()
            .flat_map(|r| &r.row.targets)
            .find_map(|t| {
                if let Action::Copy(span) = &t.action {
                    Some(span.clone())
                } else {
                    None
                }
            })
            .unwrap();
        assert_eq!(text[range].trim_end(), "let 中文 = 7;");
        h.click(arrow(&h, start));
        assert!(icon_is(&h, start, ph::CARET_DOWN));
        assert!(h.view().rows.iter().any(|p| p.row.start == inside));
        h.click(arrow(&h, start));
        h.click(language);
        assert!(h.app.overlays.commands.is_some());
        assert_eq!(h.text(), text);
        assert_eq!(h.editor().revision, 0);
        assert!(!h.editor().dirty());
    }
}

#[test]
fn folded_code_stays_visible_in_source_and_reveals_on_search() {
    let text = "前言\n\n~~~\nhidden text\n~~~";
    let mut h = Harness::new(text);
    let block = text.find("~~~").unwrap();
    let body = text.find("hidden").unwrap();
    h.click(arrow(&h, block));
    h.key(Key::Slash, CTRL_SHIFT);
    assert!(h.other().rows.iter().any(|r| r.row.start == body));
    assert!(!h.view().rows.iter().any(|r| r.row.start == body));
    h.key(Key::F, CTRL);
    h.event(Event::Text("hidden".into()));
    h.idle();
    assert_eq!(h.editor().selected(), "hidden");
    assert!(h.view().rows.iter().any(|r| r.row.start == body));
    assert_eq!(h.editor().navigation.fold_count(), 0);
    assert_eq!(h.text(), text);
}

#[test]
fn repeated_arrow_clicks_never_select_source_or_move_a_trailing_caret() {
    for newline in ["\n", "\r\n"] {
        let text = "~~~text\nhello\n~~~\n".replace('\n', newline);
        let mut h = Harness::new(&text);
        h.app.tab_mut().edit.mov(text.len(), false);
        let button = arrow(&h, 0);
        for expected in [1, 0, 1] {
            for down in [true, false] {
                h.time -= 0.15;
                h.pointer(button, down, Modifiers::NONE);
            }
            assert_eq!(h.editor().navigation.fold_count(), expected);
            assert_eq!(h.editor().sel, Selection::at(text.len()));
        }
        h.app.tab_mut().edit.mov(text.len(), false);
        assert_eq!(h.editor().navigation.fold_count(), 1);
        assert_eq!(h.text(), text);
    }
}
