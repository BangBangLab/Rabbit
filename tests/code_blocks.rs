use rabbit_markdown::{
    edit::{Editor, Format, Selection},
    syntax::{
        BlockKind,
        code::{self, Grammar, State, Tone},
    },
};
fn text(e: &Editor) -> String {
    e.buf.full_text().unwrap()
}

#[test]
fn languages_update_fences_without_replacing_attrs_or_selected_content() {
    for (start, expected) in [
        ("   ```rust,ignore", "   ```python,ignore"),
        ("~~~ rs title=\"代码.rs\"", "~~~ python title=\"代码.rs\""),
        (
            "~~~  {#example .rust .numberLines}",
            "~~~  {#example .python .numberLines}",
        ),
        ("~~~  {.rust}", "~~~  {.python}"),
        ("~~~  {#example}", "~~~  python {#example}"),
        ("~~~", "~~~python"),
        ("~~~    ", "~~~    python"),
    ] {
        let fence = if start.contains('~') { "~~~" } else { "```" };
        let tail = format!("\r\n第一行\r\n代码 A\r\n{fence}\r\n");
        let sample = format!("{start}{tail}");
        let mut e = Editor::text(&sample);
        let at = sample.find("代码 A").unwrap();
        e.select(at + "代码".len(), at);
        let before = e.sel;
        e.set_code_language("python").unwrap();
        assert_eq!(text(&e), format!("{expected}{tail}"));
        assert_eq!(e.code_language().as_deref(), Some("python"));
        assert!(e.sel.head < e.sel.anchor);
        assert_eq!(e.selected(), "代码");
        assert!(e.set_code_language("tag\nbad").is_err());
        e.undo();
        assert_eq!(text(&e), sample);
        assert_eq!(e.sel, before);
        e.redo();
        e.set_code_language("mermaid").unwrap();
        assert!(matches!(e.syntax.blocks[0].kind, BlockKind::Mermaid));
        e.set_code_language("math").unwrap();
        assert!(matches!(e.syntax.blocks[0].kind, BlockKind::Math));
        e.set_code_language("openui").unwrap();
        assert!(matches!(e.syntax.blocks[0].kind, BlockKind::OpenUi));
    }
}

#[test]
fn wrapping_existing_fence_examples_and_unwrapping_preserve_markdown() {
    for src in [
        "代码示例\n```rust\nfn main(){}\n```",
        "代码示例\r\n```\r\n~~~~\r\n```\r\n",
        "甲\n乙\n",
        "段落",
        "普通文本\r\n\n\r\n结尾",
    ] {
        let mut e = Editor::text(src);
        e.select(src.len(), 0);
        e.set_code_language("markdown").unwrap();
        assert!(e.syntax.blocks[0].closed);
        assert_eq!(e.syntax.blocks.len(), 1);
        assert_eq!(e.selected(), src);
        assert_eq!(e.code_language().as_deref(), Some("markdown"));
        e.format(Format::Code);
        assert_eq!(text(&e), src);
        e.undo();
        assert_eq!(e.selected(), src);
        e.undo();
        assert_eq!(text(&e), src);
    }
}

#[test]
fn smart_indentation_handles_pairs_comments_crlf_and_python_colons() {
    for (tag, left, right, result) in [
        ("rust", "fn 主函数() {", "}", "\r\n    ^\r\n}"),
        ("js", "let xs = [", "   ]", "\r\n  ^\r\n]"),
        ("py", "if 数量 > 0: # 说明", "", "\r\n    ^"),
        ("python", "  if ok:", "", "\r\n    ^"),
        ("go", "\tif ok {", "}", "\r\n\t\t^\r\n\t}"),
        ("yaml", "名称:", "", "\r\n  ^"),
        ("python", "a = '文字:'", "", "\r\n^"),
        ("rust", "    // {", "", "\r\n    ^"),
        ("text", "注释{", "}", "\r\n^}"),
        ("rust", "    let x = 2;", "", "\r\n    ^"),
        ("python", "    '''未结束：:", "", "\r\n    ^"),
    ] {
        let prefix = format!("```{tag}\r\n{left}");
        let src = format!("{prefix}{right}\r\n```");
        let mut e = Editor::text(&src);
        e.mov(prefix.len(), false);
        e.enter(false);
        let expected = format!("{prefix}{result}\r\n```");
        assert_eq!(text(&e), expected.replace('^', ""), "{src:?}");
        assert_eq!(e.sel, Selection::at(expected.find('^').unwrap()));
        e.undo();
        assert_eq!(text(&e), src);
        assert_eq!(e.sel.head, prefix.len());
    }
}

#[test]
fn language_tokens_roundtrip_with_unicode_and_multiline_state() {
    let mut state = State::Normal;
    for (lang, lines) in [
        (
            "rs",
            &[
                "fn foo<'a>(s: &'a str) {",
                "  /* 中文",
                "     注释 */ f(1_000);",
                " let name = r##\"raw",
                "string\"##; }",
            ][..],
        ),
        (
            "py",
            &["if True:", "    \"\"\" doc # 测试", "    done \"\"\" # ok"][..],
        ),
        ("sql", &["SELECT x, 1.2e-3 FROM test -- 说明"][..]),
        ("json", &["{\"名字\":\"刘 x\",\"工具\":true}"][..]),
    ] {
        for s in lines {
            let mut output = String::new();
            code::scan(code::grammar(lang), s, &mut state, |tone, token| {
                output.push_str(token);
                if token.contains("注释") {
                    assert_eq!(tone, Tone::Comment);
                }
                if token.contains("SELECT") {
                    assert_eq!(tone, Tone::Keyword);
                }
                if token.contains("名字") || token == "'a" {
                    assert_eq!(tone, Tone::Variable);
                }
                if token.contains("doc #") || token.contains("string\"") {
                    assert_eq!(tone, Tone::String);
                }
            });
            assert_eq!(&output, s);
        }
        assert_eq!(state, State::Normal);
    }
    assert_eq!(code::grammar("tsx"), Grammar::TypeScript);
    for entry in code::LANGUAGES {
        for s in [
            "☕🌸\tX='\\界' // 中🌏😀 ",
            "café ## 3 { / [ #? ] \\/<Θ>()",
            "``` ['句]'''<=>",
        ] {
            let mut out = String::new();
            code::scan(entry.grammar, s, &mut State::Normal, |_, part| {
                out.push_str(part)
            });
            assert_eq!(out, s);
        }
    }
    assert_eq!(code::grammar("openui"), Grammar::OpenUi);
    assert_eq!(code::grammar("openui-lang"), Grammar::OpenUi);
    assert_eq!(code::grammar("oui"), Grammar::OpenUi);
    let openui_line = "$tab = \"概览\" // 注释\nroot = Card([@Sum(vals), true, 42])";
    let mut tones = Vec::new();
    let mut out = String::new();
    for line in openui_line.lines() {
        code::scan(Grammar::OpenUi, line, &mut State::Normal, |tone, part| {
            out.push_str(part);
            tones.push((tone, part.to_string()));
        });
        out.push('\n');
    }
    out.pop();
    assert_eq!(out, openui_line);
    assert!(
        tones
            .iter()
            .any(|(t, s)| *t == Tone::Variable && s == "$tab")
    );
    assert!(
        tones
            .iter()
            .any(|(t, s)| *t == Tone::Comment && s.contains("注释"))
    );
    assert!(tones.iter().any(|(t, s)| *t == Tone::Type && s == "Card"));
    assert!(
        tones
            .iter()
            .any(|(t, s)| *t == Tone::Function && s == "@Sum")
    );
    assert!(
        tones
            .iter()
            .any(|(t, s)| *t == Tone::Keyword && s == "true")
    );
    assert!(tones.iter().any(|(t, s)| *t == Tone::Number && s == "42"));
}
