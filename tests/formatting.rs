use rabbit_markdown::{
    edit::{Editor, Format, Selection},
    syntax::{Style, inline},
};

fn text(editor: &Editor) -> String {
    editor.buf.full_text().unwrap()
}

#[test]
fn link_edits_preserve_titles_and_relative_paths_and_detect_stale_drafts() {
    for (src, label) in [
        ("[说明](<第一 章.md> \"旁注\")", "说明"),
        ("[**文稿**](<第一 章.md> \"旁注\")", "**文稿**"),
    ] {
        let mut e = Editor::text(src);
        e.mov(2, false);
        let mut draft = e.link_draft().unwrap();
        assert_eq!(draft.label, label);
        assert_eq!(draft.url, "第一 章.md");
        assert_eq!(draft.markdown().unwrap(), src);
        draft.url = "笔记/另 一节(2).md#例子".into();
        draft.apply(&mut e, false).unwrap();
        assert_eq!(
            text(&e),
            format!("[{label}](<笔记/另%20一节%282%29.md#例子> \"旁注\")")
        );
        assert!(draft.apply(&mut e, true).is_err());
        e.link_draft().unwrap().apply(&mut e, true).unwrap();
        assert_eq!(text(&e), label);
        e.undo();
        e.undo();
        assert_eq!(text(&e), src);
        e.format(Format::Link);
        assert_eq!(e.selected(), "第一 章.md");
    }
}

#[test]
fn reference_link_paste_and_duplicate_heading_names() {
    let mut e = Editor::text(
        "# 项目\n# **项目**\n# 项目 {#third}\n\n[原文][地址] 与 [地址]\n\n[地址]: https://example.com",
    );
    let headings = e
        .syntax
        .heading_links()
        .map(|(_, _, id)| id)
        .collect::<Vec<_>>();
    assert_eq!(headings, ["项目", "项目-1", "third"]);
    let start = text(&e).find("原文").unwrap();
    e.select(start, start + "原文".len());
    let mut draft = e.link_draft().unwrap();
    assert_eq!(draft.url, "https://example.com");
    draft.label = "新名".into();
    assert_eq!(draft.markdown().unwrap(), "[新名][地址]");
    assert!(e.paste_link("https://example.org"));
    assert!(text(&e).contains("[原文](https://example.org) 与 [地址]"));
    e.undo();
    let end = text(&e).find("与 [地址]").unwrap() + "与 [".len();
    e.mov(end, false);
    let mut draft = e.link_draft().unwrap();
    draft.label = "分组".into();
    draft.apply(&mut e, false).unwrap();
    assert!(text(&e).contains("[分组][地址]"));
    let mut e = Editor::text("阅读 这篇  文章");
    e.select("阅读".len(), "阅读 这篇  ".len());
    assert!(e.paste_link("https://example.com/(a)"));
    assert_eq!(text(&e), "阅读 [这篇](https://example.com/%28a%29)  文章");
}

#[test]
fn ordered_lists_keep_their_punctuation_and_renumber_just_the_next_siblings() {
    let source = "08) 选择文稿\r\n    1. 甲\r\n    2. 乙\r\n09) 写字\r\n10) 导出\r\n20) 另起编号";
    let mut e = Editor::text(source);
    e.mov("08) 选择".len(), false);
    e.enter(false);
    assert_eq!(
        text(&e),
        "08) 选择\r\n09) 文稿\r\n    1. 甲\r\n    2. 乙\r\n10) 写字\r\n11) 导出\r\n20) 另起编号"
    );
    assert_eq!(e.sel, Selection::at("08) 选择\r\n09) ".len()));
    e.undo();
    assert_eq!(text(&e), source);
    e.mov(source.find("乙").unwrap() + "乙".len(), false);
    e.enter(false);
    assert!(text(&e).contains("    3. \r\n09)"));
    e.enter(false);
    assert!(text(&e).contains("    2. 乙\r\n09) \r\n10) 写字\r\n11) 导出"));
    e.undo();
    e.undo();
    assert_eq!(text(&e), source);
}

#[test]
fn list_exit_and_blank_lines_do_not_damage_adjacent_blocks() {
    for (original, expected) in [
        ("* [X] 第一件", "* [X] 第一件\n* [ ] "),
        ("+ [ ] 未完", "+ [ ] 未完\n+ [ ] "),
        ("> > 引用", "> > 引用\n> > "),
        ("> > ", "> "),
        ("- 上级\n  + ", "- 上级\n- "),
        ("1. ", ""),
        ("    独立文本\n    8. ", "    独立文本\n"),
    ] {
        let mut e = Editor::text(original);
        e.mov(e.buf.len(), false);
        e.enter(false);
        assert_eq!(text(&e), expected);
    }
    for (before, after, expected) in [
        ("", "\n正文", "---\n正文"),
        ("\n", "正文", "\n---\n正文"),
        ("正文", "\n下文", "正文\n\n---\n下文"),
        ("正文\r\n", "\r\n下文", "正文\r\n\r\n---\r\n下文"),
        ("正文\n  \n", "下文", "正文\n  \n---\n下文"),
    ] {
        let mut e = Editor::text(format!("{before}{after}"));
        e.mov(before.len(), false);
        e.format(Format::Rule);
        assert_eq!(text(&e), expected);
        assert!(e.current().text.ends_with('文'));
        e.undo();
        assert_eq!(text(&e), format!("{before}{after}"));
    }
}

#[test]
fn formatting_multiple_paragraphs_and_cells_preserves_markdown_structure() {
    let source = "# 标题 {#一个}\r\n\r\n1) 项目\r\n    - [x] 选项\r\n> 提示  \r\n\r\n| 题目 | 内容 |\r\n| --- | --- |\r\n| A | 测试 |\r\n\r\n```txt\r\n1. unchanged\r\n```\r\n$$\r\nx+y\r\n$$\r\n\r\n---\r\n\r\n<!-- pagebreak -->\r\n\r\n正文";
    let mut editor = Editor::text(source);
    editor.select(editor.buf.len(), 0);
    editor.format(Format::Bold);
    let expected = [
        "标题", "项目", "选项", "提示", "题目", "内容", "A", "测试", "正文",
    ]
    .into_iter()
    .fold(source.into(), |s: String, word| {
        s.replace(word, &format!("**{word}**"))
    });
    assert_eq!(text(&editor), expected);
    assert!(editor.sel.head < editor.sel.anchor);
    editor.format(Format::Bold);
    assert_eq!(text(&editor), source);
    editor.undo();
    assert_eq!(text(&editor), expected);
    editor.undo();
    assert_eq!(
        editor.sel,
        Selection {
            anchor: source.len(),
            head: 0
        }
    );
    assert!(!editor.dirty());
}

#[test]
fn toggle_at_the_caret_partial_removal_and_merging() {
    let mut editor = Editor::text("序 **甲乙丙** 后");
    let start = "序 **甲".len();
    editor.mov(start, false);
    assert_eq!(editor.inline_formats(), [Format::Bold]);
    editor.format(Format::Bold);
    assert_eq!(text(&editor), "序 甲乙丙 后");
    assert_eq!(editor.sel.head, "序 甲".len());
    editor.undo();
    editor.select(start, start + "乙".len());
    editor.format(Format::Bold);
    assert_eq!(text(&editor), "序 **甲**乙**丙** 后");
    assert_eq!(editor.selected(), "乙");
    editor.format(Format::Bold);
    assert_eq!(text(&editor), "序 **甲乙丙** 后");
    assert_eq!(editor.selected(), "乙");
    editor.mov("序 **甲乙丙".len(), false);
    let revision = editor.revision;
    editor.format(Format::Bold);
    assert_eq!(editor.revision, revision);
    assert!(editor.inline_formats().is_empty());
    editor.insert("丁");
    assert_eq!(text(&editor), "序 **甲乙丙**丁 后");
}

#[test]
fn no_stray_delimiters_when_combining_styles_or_editing_literals() {
    for (source, style, expected) in [
        ("　 空格  ", Format::Italic, "　 *空格*  "),
        ("**已有** 与文字", Format::Bold, "**已有 与文字**"),
        ("__换一种__", Format::Bold, "换一种"),
        ("<u>标记</u>", Format::Underline, "标记"),
        ("**粗体**", Format::Italic, "***粗体***"),
        ("`a`+`b`", Format::InlineCode, "`` `a`+`b` ``"),
        ("使用 `x`", Format::InlineCode, "`` 使用 `x` ``"),
        (r"\(x+y\)", Format::InlineMath, "x+y"),
    ] {
        let mut editor = Editor::text(source);
        editor.select_all();
        editor.format(style);
        assert_eq!(text(&editor), expected, "{source}");
        if style == Format::InlineCode {
            let parsed = inline(expected);
            assert_eq!(parsed.len(), 1);
            assert_eq!(parsed[0].style, Style::Code);
            assert_eq!(&expected[parsed[0].inner.clone()], source);
            editor.format(style);
            assert_eq!(text(&editor), source);
        }
    }
}

#[test]
fn toggles_follow_commonmark_nesting_and_selection_endpoints() {
    let mut editor = Editor::text("开头 **已有** 结尾");
    editor.select("开头 ".len(), "开头 **已有".len());
    editor.format(Format::Bold);
    assert_eq!(text(&editor), "开头 已有 结尾");
    for style in [Format::Bold, Format::Italic, Format::Underline] {
        editor.format(style);
        assert!(
            editor.inline_formats().contains(&style),
            "{style:?} {:?}",
            text(&editor)
        );
    }
    assert_eq!(text(&editor), "开头 ***<u>已有</u>*** 结尾");
    editor.format(Format::Underline);
    editor.format(Format::Italic);
    editor.format(Format::Bold);
    assert_eq!(text(&editor), "开头 已有 结尾");
}

#[test]
fn mixed_task_selection_preserves_checked_boxes_and_protected_blocks() {
    let protected = "\r\n\n~~~mermaid\nflowchart LR\nA --> B\n~~~\r\n\n~~~rust\nfn main() {}\n~~~\n\n| A | B |\n|---|---|\n| 1 | 2 |\n\n\\[\nx+y\n\\]\n\n---\n\n<!-- pagebreak -->\n\n[笔记]: path\n[^1]: 内容\n";
    let src = format!("* [X] 写作\r\n  + 修改\n    - [x] 参考{protected}交稿\r\n");
    let expected = format!("* [X] 写作\r\n  + [ ] 修改\n    - [x] 参考{protected}- [ ] 交稿\r\n");
    for reverse in [true, false] {
        let mut e = Editor::text(&src);
        if reverse {
            e.select(e.buf.len(), 0)
        } else {
            e.select_all()
        }
        let original = e.sel;
        e.format(Format::Task);
        assert_eq!(text(&e), expected);
        assert_eq!(e.sel.anchor > e.sel.head, reverse);
        e.format(Format::Task);
        assert_eq!(
            text(&e),
            format!("写作\r\n  修改\n    参考{protected}交稿\r\n")
        );
        e.undo();
        assert_eq!(text(&e), expected);
        e.undo();
        assert_eq!(text(&e), src);
        assert_eq!(e.sel, original);
        assert!(!e.dirty());
    }
}

#[test]
fn numbering_tracks_siblings_restarts_and_selection_boundaries() {
    let source = "08) 标题\n    子项 A\n\t子项 B\n内容\n15) 跳号\n补充\n\n单独一组\n后面";
    let mut e = Editor::text(source);
    e.select(source.find("标题").unwrap(), source.find("后面").unwrap());
    e.format(Format::Number);
    assert_eq!(
        text(&e),
        "08) 标题\n    1. 子项 A\n\t2. 子项 B\n09) 内容\n15) 跳号\n16) 补充\n\n1. 单独一组\n后面"
    );
    assert!(e.selected().ends_with("单独一组\n"));
    e.format(Format::Number);
    assert_eq!(
        text(&e),
        "标题\n    子项 A\n\t子项 B\n内容\n跳号\n补充\n\n单独一组\n后面"
    );
    e.undo();
    e.undo();
    assert_eq!(text(&e), source);
}

#[test]
fn quote_is_an_outer_layer_and_does_not_eat_nested_list_indentation() {
    let mut e = Editor::text("# 标题\n\n1. 一\n    * [x] 二\n  + 三\n");
    let original = text(&e);
    e.select_all();
    e.format(Format::Quote);
    assert_eq!(text(&e), "> # 标题\n\n> 1. 一\n>     * [x] 二\n>   + 三\n");
    e.format(Format::Quote);
    assert_eq!(text(&e), original);
    let mut e = Editor::text("> > * [X] 甲\n> > 乙\n> > \n> > 丙");
    e.select_all();
    e.format(Format::Task);
    assert_eq!(text(&e), "> > * [X] 甲\n> > - [ ] 乙\n> > \n> > - [ ] 丙");
}

#[test]
fn setext_conversion_includes_both_lines_and_preserves_direction_and_newlines() {
    let src = "开头\r\n\r\n第一节\r\n===\r\n正文\n第二节\n---\n\n尾声";
    let mut e = Editor::text(src);
    e.select(src.find("---").unwrap() + 2, src.find("第一").unwrap());
    e.format(Format::Heading(3));
    assert_eq!(
        text(&e),
        "开头\r\n\r\n### 第一节\r\n### 正文\n### 第二节\n\n尾声"
    );
    assert!(e.sel.anchor > e.sel.head);
    assert_eq!(e.selected(), "第一节\r\n### 正文\n### 第二节");
    e.format(Format::Heading(0));
    assert_eq!(text(&e), "开头\r\n\r\n第一节\r\n正文\n第二节\n\n尾声");
    e.undo();
    e.undo();
    assert_eq!(text(&e), src);
    e.mov(src.find("===").unwrap() + 1, false);
    e.format(Format::Heading(2));
    assert_eq!(
        text(&e),
        "开头\r\n\r\n## 第一节\r\n正文\n第二节\n---\n\n尾声"
    );
    assert_eq!(e.sel.head, "开头\r\n\r\n## 第一节".len());
    let revision = e.revision;
    e.format(Format::Heading(2));
    assert_eq!(e.revision, revision);
}

#[test]
fn paragraph_boundaries_with_empty_lines_wrapping_and_an_incomplete_index() {
    let mut empty = Editor::text("");
    empty.format(Format::Task);
    empty.insert("记录");
    assert_eq!(text(&empty), "- [ ] 记录");
    let mut e = Editor::text("原".repeat(10_000) + "\n新段落");
    e.mov(15_000, false);
    e.format(Format::Heading(2));
    assert!(!e.dirty());
    e.select(15_000, e.buf.len());
    e.format(Format::Bullet);
    assert_eq!(text(&e), "原".repeat(10_000) + "\n- 新段落");
    let prefix = "序言段落\n".repeat(30_000);
    let mut e = Editor::text(format!("{prefix}一\n~~~\n* 不要改\n~~~\n二"));
    assert!(!e.indexed_full);
    e.select(prefix.len(), e.buf.len());
    e.format(Format::Task);
    assert_eq!(
        text(&e),
        format!("{prefix}- [ ] 一\n~~~\n* 不要改\n~~~\n- [ ] 二")
    );
}

#[test]
fn indent_preserves_mixed_newlines_and_keeps_partial_selection() {
    let mut e = Editor::text("  甲乙\r\n\n丙丁\n后");
    let src = text(&e);
    e.select(src.find("丁").unwrap(), src.find("乙").unwrap());
    let sel = e.sel;
    e.indent(false);
    assert_eq!(text(&e), "      甲乙\r\n\n    丙丁\n后");
    assert_eq!(e.selected(), "乙\r\n\n    丙");
    assert!(e.sel.anchor > e.sel.head);
    e.indent(true);
    assert_eq!(text(&e), src);
    assert_eq!(e.sel, sel);
}

#[test]
fn tasks_inside_quotes_have_independent_continuation_and_indent() {
    let src = "> > * [X] 写字";
    let mut e = Editor::text(src);
    e.mov(e.buf.len(), false);
    e.enter(false);
    assert_eq!(text(&e), "> > * [X] 写字\n> > * [ ] ");
    e.toggle_task(0);
    assert!(text(&e).starts_with("> > * [ ] 写字"));
    assert!(e.indent_list());
    assert!(text(&e).ends_with("> >     * [ ] "));
    e.indent(true);
    e.enter(false);
    assert!(text(&e).ends_with("> > "));
    e.enter(false);
    assert!(text(&e).ends_with("\n> "));
    e.enter(false);
    assert!(text(&e).ends_with('\n'));
    let mut e = Editor::text("> 07) 阅读\n> 08) 思考\n09) 结论");
    e.mov("> 07) 阅读".len(), false);
    e.enter(false);
    assert_eq!(text(&e), "> 07) 阅读\n> 08) \n> 09) 思考\n09) 结论");
    e.select_all();
    e.format(Format::Bold);
    assert_eq!(
        text(&e),
        "> 07) **阅读**\n> 08) \n> 09) **思考**\n09) **结论**"
    );
}

#[test]
fn enter_after_plain_indented_text_preserves_whitespace() {
    for (before, after) in [
        ("    正文", "\n    "),
        ("  ", "\n  "),
        ("\t甲", "\n\t"),
        (">     内容", "\n> "),
    ] {
        let mut e = Editor::text(before);
        e.mov(e.buf.len(), false);
        e.enter(false);
        assert_eq!(text(&e), format!("{before}{after}"));
    }
}
