use rabbit_markdown::{
    buffer::Buffer,
    convert::job::Scope,
    edit::{Editor, Section},
    syntax::{FOREGROUND, Structure},
};

#[test]
fn export_finds_sections_beyond_the_initial_outline() {
    let tail = "# 末章 {#end}\r\n正文\r\n## 子标题\r\n结尾";
    let source = format!(
        "# 开篇\r\n{}\r\n{tail}",
        "正文\r\n".repeat(FOREGROUND / 8 + 1)
    );
    let editor = Editor::text(source);
    assert!(!editor.indexed_full);
    assert_eq!(editor.section(0), None);
    for name in [" 末章 ", "末章 {#end}"] {
        let part = Scope::Section(name.into())
            .select(editor.buf.clone())
            .unwrap();
        assert_eq!(part.full_text().unwrap(), tail);
    }
}

#[test]
fn section_export_rejects_duplicate_labels_and_incomplete_boundaries() {
    let source = Buffer::new("# 标题 {#a}\n甲\n# 标题 {#b}\n乙");
    assert!(Scope::Section("标题".into()).select(source).is_err());

    let source = format!("# 开篇\n# 尾篇\n{}# 开篇\n", "## 小节\n".repeat(20_000));
    let editor = Editor::text(source);
    assert!(editor.indexed_full && editor.syntax.truncated);
    let first: Section = editor.section(0).unwrap();
    assert_eq!(first.end, "# 开篇\n".len());
    assert_eq!(editor.section(first.end), None);
    // The first section is closed, but its label also occurs beyond the index.
    let error = Scope::Section("开篇".into())
        .select(editor.buf.clone())
        .err()
        .unwrap();
    assert!(error.to_string().contains("同名标题"));
    // The editor's heading limit must not reject a unique named export.
    let tail = Scope::Section("尾篇".into()).select(editor.buf).unwrap();
    assert_eq!(
        tail.full_text().unwrap(),
        format!("# 尾篇\n{}", "## 小节\n".repeat(20_000))
    );
    let over_budget = Buffer::new(format!("# 开篇\n# 尾篇\n{}", "## 小节\n".repeat(100_000)));
    assert!(Scope::Section("开篇".into()).select(over_budget).is_err());
}

#[test]
fn replacing_the_outline_discards_in_flight_scans_and_folds() {
    let mut editor = Editor::text("# A\none\n# B\ntwo");
    for reorder in [true, false] {
        assert!(editor.toggle_section(0));
        let before = editor.buf.clone();
        let revision = editor.revision;
        editor.begin_scan();
        if reorder {
            editor.move_section(0, "# A\none\n".len(), true).unwrap();
        } else {
            editor.change_section_depth(0, true).unwrap();
        }
        assert_eq!(editor.navigation.fold_count(), 0);
        assert!(!editor.install_scan(revision, Structure::scan(&before)));
        assert_structure(&editor);
    }
}

#[test]
fn outline_replay_is_bounded_for_noncontiguous_edits() {
    for edits in [64, 65] {
        let mut editor = Editor::text("# Original\n");
        let before = editor.buf.clone();
        let revision = editor.revision;
        editor.begin_scan();
        for i in 0..edits {
            // Always prepend so adjacent insertions cannot be coalesced.
            editor.replace(0..0, &format!("# {i}\n"));
        }
        assert_eq!(editor.scanning(revision), edits == 64);
        assert_eq!(
            editor.install_scan(revision, Structure::scan(&before)),
            edits == 64
        );
        assert_structure(&editor);
    }
}

fn assert_structure(e: &Editor) {
    let fresh = Structure::scan_until(&e.buf, e.buf.len(), || false);
    assert_eq!(
        format!("{:?}", fresh.headings),
        format!("{:?}", e.syntax.headings)
    );
    assert_eq!(
        format!("{:?}", fresh.blocks),
        format!("{:?}", e.syntax.blocks)
    );
    assert_eq!(fresh.footnotes, e.syntax.footnotes);
}

#[test]
fn move_nested_sections_keep_selection_structure_and_eof() {
    let a = "# 甲\n\n这一段有**重点**\n\n## 求和\n\n$$\nx=2\n$$\n\n~~~rust\n# 这不是标题\n~~~";
    let b = "乙\n===\n\n## 图像\n\n~~~mermaid\nflowchart LR\nA-->B\n~~~\n\n[^x]: 注释";
    let c = "# 丙\n| 分类 | 计数 |\n| --- | --- |\n| 夏 | 20 |";
    for nl in ["\n", "\r\n"] {
        for tail in ["", "\n", "\n\n"] {
            let before = format!("{a}\n\n{b}\n\n{c}{tail}").replace('\n', nl);
            let after = format!("{b}\n\n{c}\n\n{a}{tail}").replace('\n', nl);
            let mut e = Editor::text(before.clone());
            let at = before.find("重点").unwrap();
            e.select(at, at + "重点".len());
            let selected = e.sel;
            let original = e.buf.clone();
            let next = before.find("# 丙").unwrap();
            let new = e.move_section(at, next, true).unwrap();
            assert_eq!(e.buf.full_text().unwrap(), after);
            assert_eq!(new, after.find("# 甲").unwrap());
            assert_eq!(e.selected(), "重点");
            assert_eq!(original.full_text().unwrap(), before);
            assert_eq!(e.adjacent_section(new, false), after.find("# 丙"));
            assert_structure(&e);
            e.undo();
            assert_eq!(e.sel, selected);
            assert_eq!(e.buf.full_text().unwrap(), before);
            assert_structure(&e);
            e.redo();
            assert_structure(&e);
            assert_eq!(e.move_section(new, 0, false).unwrap(), 0);
            assert_eq!(e.buf.full_text().unwrap(), before);
            assert_structure(&e);
        }
    }
}

#[test]
fn empty_headings_adjacent_blocks_and_unsafe_moves() {
    for (s, expected) in [
        ("# 甲\n# 乙", "# 乙\n# 甲"),
        ("甲\n---\n乙\n---\n", "乙\n---\n甲\n---\n"),
        ("# 甲\n\n# 乙\n", "# 乙\n\n# 甲\n"),
        ("# 甲\n$$x$$\n# 乙\n\n", "# 乙\n# 甲\n$$x$$\n\n"),
    ] {
        let mut e = Editor::text(s);
        let other = e.adjacent_section(0, true).unwrap();
        assert!(e.move_section(0, other, false).is_err());
        assert!(!e.can_undo());
        e.move_section(other, 0, false).unwrap();
        assert_eq!(e.buf.full_text().unwrap(), expected);
        assert_structure(&e);
    }
    let s = "# 第一篇\n## 子题\n# 第二篇\n~~~rust\nfn unfinished()";
    let mut e = Editor::text(s);
    assert!(e.move_section(0, s.find("##").unwrap(), true).is_err());
    assert!(e.move_section(0, s.find("# 第二").unwrap(), true).is_err());
    assert_eq!(e.buf.full_text().unwrap(), s);
    assert!(!e.can_undo());
}

#[test]
fn reordering_a_paged_document_keeps_real_line_numbers() {
    use std::io::Write;
    let mut file = tempfile::tempfile().unwrap();
    let body = "正文内容不应当被重新存储\n".repeat(600_000);
    let a = format!("# 甲\n{body}\n");
    let b = "# 乙\n第二章";
    write!(file, "{a}{b}").unwrap();
    let original = Buffer::from_file(file, 0, a.len() + b.len()).unwrap();
    let mut e = Editor::new(original.clone(), "\n", true);
    e.syntax = Structure::scan_until(&e.buf, e.buf.len(), || false);
    e.indexed_full = true;
    let n = e.move_section(0, a.len(), true).unwrap();
    assert_eq!(n, b.len() + 2);
    assert_eq!(e.buf.line_from(0).text, "# 乙");
    assert_eq!(e.buf.line_from(n).text, "# 甲");
    assert_eq!(e.buf.len(), original.len());
    assert!(e.indexed_full);
    assert_structure(&e);
    let start = std::time::Instant::now();
    while e.buf.indexed() < 1. {
        assert!(start.elapsed().as_secs() < 6);
        std::thread::yield_now();
    }
    assert_eq!(e.buf.line_count(), original.line_count());
    assert_eq!(e.buf.goto_line(4), Some(n));
    assert!(original.len() > 16 * 1024 * 1024);
    let mut bytes = vec![];
    e.buf.checkpoint(Some(&original), &mut bytes).unwrap();
    assert!(
        bytes.len() < 192,
        "reordered checkpoint was {} bytes",
        bytes.len()
    );
    let restored = Buffer::restore_checkpoint(Some(&original), &mut &bytes[..]).unwrap();
    assert_eq!(restored.full_text().unwrap(), e.buf.full_text().unwrap());
    assert_eq!(restored.line_number(n), Some(4));
    assert_eq!(restored.goto_line(4), Some(n));
    e.undo();
    assert!(e.buf.same(&original));
}

#[test]
fn heading_depth_is_atomic_for_setext_atx_anchors_and_fenced_text() {
    let src = "文稿\r\n====\r\n\r\n子标题 {#topic}\r\n---\r\n\r\n~~~\r\n## 示例\r\n~~~\r\n### 详情\r\n后续内容\r\n# 下一篇";
    let mut e = Editor::text(src);
    let start = src.find("后续").unwrap();
    e.select(start + "后续".len(), start);
    e.change_section_depth(0, true).unwrap();
    assert_eq!(e.selected(), "后续");
    assert!(e.sel.anchor > e.sel.head);
    assert_eq!(
        e.buf.full_text().unwrap(),
        "文稿\r\n----\r\n\r\n### 子标题 {#topic}\r\n\r\n~~~\r\n## 示例\r\n~~~\r\n#### 详情\r\n后续内容\r\n# 下一篇"
    );
    assert_structure(&e);
    e.undo();
    assert_eq!(e.buf.full_text().unwrap(), src);
    assert_eq!(e.selected(), "后续");
    assert!(e.change_section_depth(0, false).is_err());
    let mut e = Editor::text("## 原始\n###### 最深的标题\n# 同级分界");
    let snapshot = e.buf.clone();
    assert!(e.change_section_depth(0, true).is_err());
    assert!(e.buf.same(&snapshot) && !e.can_undo());
    e.change_section_depth(0, false).unwrap();
    assert_eq!(
        e.buf.full_text().unwrap(),
        "# 原始\n##### 最深的标题\n# 同级分界"
    );
}

#[test]
fn repeated_moves_match_a_text_reference_and_a_fresh_index() {
    let mut chapters = (0..35)
        .map(|i| {
            let sample = match i % 7 {
                0 => "\n\n## child\n\n~~~rust\n# literal\n~~~",
                1 => "\n\n|甲|乙|\n|---|---|\n|1|2|",
                2 => "\n\n$$\n\\frac{1}{3}\n$$",
                3 => "\n\n[ref]: https://example.org",
                4 => "\n\n[^x]: 文字",
                5 => "\n\n### 末节",
                _ => "",
            };
            format!("# chapter {i}{sample}")
        })
        .collect::<Vec<_>>();
    let mut editor = Editor::text(chapters.join("\n\n"));
    for i in 0..192 {
        let from = (i * 17 + 1) % chapters.len();
        let to = (i * 23 + 6) % chapters.len();
        if from == to {
            continue;
        }
        let position = |index: usize| chapters[..index].iter().map(|s| s.len() + 2).sum::<usize>();
        let moved = editor
            .move_section(position(from), position(to), from < to)
            .unwrap();
        let chapter = chapters.remove(from);
        chapters.insert(to, chapter);
        let expected = chapters.join("\n\n");
        assert_eq!(editor.buf.full_text().unwrap(), expected);
        assert!(expected[moved..].starts_with(&chapters[to]));
        assert_structure(&editor);
    }
}

#[test]
fn code_folds_survive_chapter_folding_and_shift_with_edits() {
    let text = "# Heading\n\n~~~js\nlet x = 42;\n~~~\n\n# End\n";
    let mut editor = Editor::text(text);
    let at = text.find("~~~").unwrap();
    assert!(editor.toggle_code_fold(at));
    assert!(editor.toggle_section(0));
    assert!(editor.toggle_section(0));
    assert!(
        editor
            .navigation
            .code_folded(editor.syntax.block(at).unwrap())
    );
    editor.replace(0..0, "intro\n");
    assert!(
        editor
            .navigation
            .code_folded(editor.syntax.block(at + 6).unwrap())
    );
    editor.replace(at + 6..at + 9, "");
    assert_eq!(editor.navigation.fold_count(), 0);
    for source in [
        "~~~js\nno closing fence",
        "~~~mermaid\nflowchart TD\n~~~",
        "$$\nx=1\n$$",
    ] {
        assert!(!Editor::text(source).toggle_code_fold(0));
    }
}

#[test]
fn editing_after_a_closed_fence_keeps_the_fold_only_on_a_separate_line() {
    for (suffix, count) in [("", 0), ("\n", 1), ("\r\nnext", 1)] {
        let mut e = Editor::text(format!("~~~js\nlet x;\n~~~{suffix}"));
        let after = e.syntax.block(0).unwrap().next;
        assert!(e.toggle_code_fold(0));
        e.replace(after..after, "text");
        assert_eq!(e.navigation.fold_count(), count);
        if count > 0 {
            assert!(e.navigation.code_folded(e.syntax.block(0).unwrap()));
        }
    }
}
