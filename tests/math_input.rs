use rabbit_markdown::edit::Editor;

fn at_marker(sample: &str) -> Editor {
    let (a, b) = sample.split_once('|').unwrap();
    let mut e = Editor::text(format!("{a}{b}"));
    e.mov(a.len(), false);
    e
}

#[test]
fn suggestions_are_inside_math_only() {
    for s in [
        r"求 $x+\fra|$ 的值",
        r"$$\fra|$$",
        r"\(x+\fra|\)",
        r"\\(x+\fra|\\)",
        r"\[x+\fra|\]",
        r"\\[x+\fra|\\]",
        "$$\n\\fra|\n$$",
        "\\[\r\n x+\\fra|\r\n\\]",
        r"$x+\fra|",
        r"\(\fra|",
        r"\\[\fra|",
        "~~~math\n\\fra|\n~~~",
        r"之前 $x$ 后面 $\fra|$",
        "<table><tr><td>$\\fra|$</td></tr></table>",
    ] {
        let mut e = at_marker(s);
        let menu = e.math_completion().unwrap_or_else(|| panic!("{s}"));
        assert_eq!(menu.choices[0].name, "frac");
        assert!(e.accept_math(&menu, 0));
        assert_eq!(e.selected(), "a");
        assert!(e.math_step(false));
        assert_eq!(e.selected(), "b");
        assert!(e.math_step(true));
        assert_eq!(e.selected(), "a");
        e.undo();
        assert_eq!(e.buf.full_text().unwrap(), s.replace('|', ""));
        assert!(!e.math_step(false));
    }
    let table = "| 名称 | 公式 |\n| --- | --- |\n| 分数 | $\\fra$ |";
    let mut e = Editor::text(table);
    e.mov(table.find(r"\fra").unwrap() + 4, false);
    let menu = e.math_completion().unwrap();
    assert_eq!(menu.choices[0].name, "frac");
    assert!(e.accept_math(&menu, 0));
    assert!(e.buf.full_text().unwrap().contains(r"$\frac{a}{b}$"));

    for s in [
        r"C:\Folder\fra|",
        r"金额 $42，地点 C:\fra|",
        r"写完 $x$ 再写 \fra|",
        r"段落 \fra|",
        r"$x\\fra|$",
        r"$$\\fra|$$",
        r"\$currency\fra|",
        "`$\\fra|$`",
        "```rust\nlet a=\"$\\fra|$\";\n```",
        "```mermaid\nA --> B[$\\fra|$]\n```",
    ] {
        assert!(at_marker(s).math_completion().is_none(), "{s}");
    }
}

#[test]
fn nested_fields_follow_multibyte_edits_and_expire_outside() {
    let mut e = at_marker(r"计算 $1+\fr|$");
    let menu = e.math_completion().unwrap();
    assert!(e.accept_math(&menu, 0));
    e.insert(r"\sqr");
    let inner = e.math_completion().unwrap();
    assert!(e.accept_math(&inner, 0));
    e.insert("面积");
    assert!(e.math_step(false));
    assert!(e.math_step(false));
    assert_eq!(e.selected(), "b");
    e.insert("2y");
    assert!(e.math_step(true));
    assert_eq!(e.selected(), r"\sqrt{面积}");
    assert!(e.math_step(false));
    assert_eq!(e.selected(), "2y");
    assert!(e.math_step(false));
    e.insert("+1");
    assert_eq!(
        e.buf.full_text().unwrap(),
        r"计算 $1+\frac{\sqrt{面积}}{2y}+1$"
    );
    assert!(!e.math_step(false));
    assert!(!e.accept_math(&menu, 0));
}

#[test]
fn a_literal_command_does_not_swallow_the_following_identifier() {
    let mut e = at_marker(r"$\alp|xyz$");
    let menu = e.math_completion().unwrap();
    assert!(e.accept_math(&menu, 0));
    assert_eq!(e.buf.full_text().unwrap(), r"$\alpha xyz$");
    e.undo();
    assert_eq!(e.buf.full_text().unwrap(), r"$\alpxyz$");
}
