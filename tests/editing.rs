use rabbit_markdown::{
    buffer::{Buffer, PAGE},
    edit::{Editor, Format},
    search,
    syntax::{BlockKind, Structure, Style, inline, math_marks},
};

fn content(e: &Editor) -> String {
    e.buf.full_text().unwrap()
}

#[test]
fn math_delimiters_escape_and_code() {
    let s =
        r#"文字 $x^2$，\(\alpha+\beta\)，\[y\]，$$z$$，\\(a\\)。`$code$`，\$5 与 $99，价格 $20"#;
    let marks = math_marks(s);
    assert_eq!(
        marks
            .iter()
            .map(|m| &s[m.inner.clone()])
            .collect::<Vec<_>>(),
        ["x^2", r"\alpha+\beta", "y", "z", "a"]
    );
    assert_eq!(
        marks
            .iter()
            .filter(|m| m.style == Style::Math { display: true })
            .count(),
        2
    );
    let text = "**粗体** [链接](https://example.org) *斜体* `foo` ~~删除~~ $a_b$";
    let styles = inline(text);
    assert_eq!(
        styles
            .iter()
            .map(|s| &text[s.inner.clone()])
            .collect::<Vec<_>>(),
        ["粗体", "链接", "斜体", "foo", "删除", "a_b"]
    );
}

#[test]
fn blocks_respect_fences_and_incremental_offsets() {
    let mut e = Editor::text(
        "# 顶部\n```mermaid\nflowchart TD\nA-->B\n```\n## 第二段\n$$\na^2\n$$\n|a|b|\n|-|-|\n|c|d|\n```rust\n# 注释\n```\n",
    );
    assert_eq!(e.syntax.headings.len(), 2);
    assert_eq!(e.syntax.blocks.len(), 4);
    assert!(matches!(
        e.syntax.block(12).unwrap().kind,
        BlockKind::Mermaid
    ));
    for (pos, ins) in [
        (0, "先写一下\n"),
        (3, "\n### 好\n"),
        (0, "```\n"),
        (1, "😊"),
        (3, "\n"),
    ] {
        let pos = e.buf.floor(pos);
        e.replace(pos..pos, ins);
        let full = Structure::scan(&e.buf);
        assert_eq!(
            format!("{:?}", e.syntax.headings),
            format!("{:?}", full.headings)
        );
        assert_eq!(
            format!("{:?}", e.syntax.blocks),
            format!("{:?}", full.blocks)
        );
    }
}

#[test]
fn edit_history_graphemes_and_crlf() {
    let mut e = Editor::text("第一行\r\n🧑‍💻e\u{301}字");
    e.mov("第一行\r\n".len(), false);
    e.delete(true, false);
    assert_eq!(content(&e), "第一行\r\ne\u{301}字");
    e.horizontal(true, false, false);
    e.delete(false, false);
    assert_eq!(content(&e), "第一行\r\n字");
    e.mov(e.sel.head, false);
    e.delete(false, false);
    assert_eq!(content(&e), "第一行字");
    e.undo();
    e.undo();
    e.undo();
    assert!(!e.dirty());
    e.redo();
    assert_eq!(content(&e), "第一行\r\ne\u{301}字");
    e.mark_saved(e.buf.clone());
    e.insert("兔");
    e.insert("子");
    e.undo();
    assert!(!e.dirty());
    assert!(!content(&e).contains("兔"));
}

#[test]
fn tasks_continue_and_toggle_formatting() {
    let mut e = Editor::text("- [ ] 写作");
    e.mov(e.buf.len(), false);
    e.toggle_task(0);
    e.enter(false);
    assert_eq!(content(&e), "- [x] 写作\n- [ ] ");
    e.enter(false);
    assert_eq!(content(&e), "- [x] 写作\n");
    e.select(6, 12);
    e.format(Format::Bold);
    assert_eq!(e.selected(), "写作");
    assert_eq!(content(&e), "- [x] **写作**\n");
    e.format(Format::Bold);
    assert_eq!(content(&e), "- [x] 写作\n");
}

#[test]
fn streaming_search_crosses_pages_and_piece_boundaries() {
    let mut b = Buffer::new(format!(
        "{}蓝色天空 {}ABC abC",
        "x".repeat(PAGE - 2),
        "y".repeat(PAGE)
    ));
    let start = PAGE - 2;
    b.splice(start + 3..start + 3, "紫");
    let m = search::find(&b, "蓝紫色", false, || false).unwrap();
    assert_eq!(m.ranges, vec![start..start + 9]);
    assert_eq!(
        search::find(&b, "abc", false, || false)
            .unwrap()
            .ranges
            .len(),
        2
    );
    assert_eq!(
        search::find(&b, "abc", true, || false)
            .unwrap()
            .ranges
            .len(),
        0
    );
    let mut e = Editor::new(b, "\n", true);
    e.replace_all(&m.ranges, "蔚蓝");
    assert!(content(&e).contains("蔚蓝天空"));
    e.undo();
    assert!(content(&e).contains("蓝紫色天空"));
}
#[test]
fn scan_journal_keeps_up_with_continuous_typing() {
    let mut editor = Editor::text(format!(
        "# 第一段\n{}## 不要丢掉这个标题\n\n```mermaid\nflowchart LR\nA-->B\n```\n",
        "原始内容 1234\n".repeat(80_000)
    ));
    assert!(!editor.indexed_full);
    let base = editor.buf.clone();
    let rev = editor.revision;
    editor.begin_scan();
    editor.mov(0, false);
    for _ in 0..300 {
        editor.insert("字");
    }
    editor.insert("\n## 插入标题\n");
    editor.mov(editor.buf.len(), false);
    editor.insert("\n### 末尾\n\n$$\nx+y\n$$\n");
    editor.replace(0..6, "新");
    assert!(editor.scanning(rev));
    assert!(editor.install_scan(rev, Structure::scan(&base)));
    assert!(editor.indexed_full);
    let s = Structure::scan(&editor.buf);
    assert_eq!(
        format!("{:?}", s.headings),
        format!("{:?}", editor.syntax.headings)
    );
    assert_eq!(
        format!("{:?}", s.blocks),
        format!("{:?}", editor.syntax.blocks)
    );
    assert_eq!(s.headings.len(), 4);
    editor.begin_scan();
    editor.undo();
    assert!(!editor.install_scan(editor.revision - 1, Structure::scan(&base)));
}

#[test]
fn random_incremental_parse_matches_clean_rebuild() {
    let mut rng = 81929_u64;
    let mut pick = |n: usize| {
        rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1);
        (rng >> 16) as usize % n
    };
    let mut e = Editor::text("# 章\n|a|b|\n|-|-|\n|1|2|\n```js\nx\n```\n".repeat(12));
    let pieces = [
        "# 标题\n",
        "\n",
        "$$\n",
        "|表格|x|\n",
        "```\n",
        "```rs\n",
        "文字",
        "|---|----|\n",
        "\r\n",
        "\\[\n",
        "\\]\n",
        "🧑‍🌾",
        "",
        "## ",
        "---",
    ];
    for step in 0..1200 {
        let from = e.buf.floor(pick(e.buf.len() + 1));
        let to = e.buf.floor(from + pick(17));
        e.replace(from..to, pieces[pick(pieces.len())]);
        let s = Structure::scan(&e.buf);
        assert_eq!(
            format!("{:?}", s.headings),
            format!("{:?}", e.syntax.headings),
            "step {step}"
        );
        assert_eq!(
            format!("{:?}", s.blocks),
            format!("{:?}", e.syntax.blocks),
            "step {step}"
        );
    }
}
#[test]
fn table_structure_edits_and_clipboard() {
    use rabbit_markdown::edit::{Alignment, TableAction::*, table::spreadsheet};
    let t = spreadsheet("甲\t乙\r\n1\t2|3\r\n4\t5\r\n").unwrap();
    assert_eq!(t, "| 甲 | 乙 |\n| --- | --- |\n| 1 | 2\\|3 |\n| 4 | 5 |");
    assert!(spreadsheet("甲\t乙\n大家好").is_none());
    let mut e = Editor::text(&t);
    e.mov(t.find('2').unwrap(), false);
    e.table_action(Align(Alignment::Center)).unwrap();
    assert!(content(&e).contains("| --- | :---: |"));
    assert_eq!(e.buf.byte(e.sel.head), Some(b'2'));
    e.table_action(Left).unwrap();
    e.insert("新列");
    assert!(content(&e).contains("| 1 | 新列 | 2\\|3 |"));
    e.table_action(DeleteColumn).unwrap();
    assert_eq!(e.selected(), "2\\|3");
    e.table_action(Below).unwrap();
    e.insert("新行");
    assert!(content(&e).contains("|  | 新行 |"));
    e.table_action(DeleteRow).unwrap();
    assert!(!content(&e).contains("新行"));
    e.undo();
    assert!(content(&e).contains("新行"));
    let mut empty = Editor::text("| 标题 | B |\n| --- | --- |");
    empty.mov(empty.buf.full_text().unwrap().find('B').unwrap(), false);
    assert!(empty.table_next(false));
    empty.insert("一");
    assert!(content(&empty).ends_with("\n| 一 |  |"));
}
#[test]
fn setext_footnotes_and_reference_definitions_follow_edits() {
    let mut e = Editor::text(
        "文档标题\n===\n\n参考 [手册][API]，[api]，![配图][pic]，脚注[^一]。\n\n```\n[api]: https://wrong.test\n```\n\n[api]: https://example.test/a\n[pic]: pictures/item.png\n[^一]: 补充说明\n",
    );
    assert_eq!(e.syntax.headings.len(), 1);
    assert_eq!(e.syntax.headings[0].level, 1);
    assert_eq!(e.syntax.footnotes.get("一").unwrap().1.as_ref(), "补充说明");
    let raw = e.buf.line_from(e.buf.goto_line(4).unwrap()).text;
    let marks = e.syntax.inline(&raw);
    assert_eq!(marks.len(), 4, "{marks:?}");
    assert_eq!(marks[0].style, Style::Link("https://example.test/a".into()));
    assert_eq!(marks[1].style, marks[0].style);
    assert_eq!(marks[2].style, Style::Image("pictures/item.png".into()));
    assert_eq!(marks[3].style, Style::Footnote("一".into()));
    let at = content(&e).find("example.test").unwrap();
    e.replace(at..at + 7, "updated");
    assert_eq!(
        e.syntax.inline(&raw)[0].style,
        Style::Link("https://updated.test/a".into())
    );
    e.mov(0, false);
    e.format(Format::Heading(3));
    assert!(content(&e).starts_with("### 文档标题\n\n"));
    assert_eq!(e.syntax.headings[0].level, 3);
}
#[test]
fn folding_handles_subsections_setext_and_shifted_positions() {
    let s = "序言\n\n主题\n===\n\n正文\n\n## 子标题\n文字\n## 另一个\n结束\n\n# 结语\n末尾";
    let mut e = Editor::text(s);
    let section = e.section(s.find("正文").unwrap()).unwrap();
    assert_eq!(section.start, s.find("主题").unwrap());
    assert_eq!(section.end, s.find("# 结语").unwrap());
    assert_eq!(&s[section.body..section.body + 1], "\n");
    let sub = s.find("## 子标题").unwrap();
    e.mov(s.find("文字").unwrap(), false);
    assert!(e.toggle_section(sub));
    assert_eq!(e.sel.head, sub + "## 子标题".len());
    assert!(e.toggle_section(section.start));
    assert_eq!(e.navigation.fold_count(), 1);
    assert_eq!(e.navigation.folded(sub), Some(section));
    assert!(!e.dirty() && !e.can_undo());
    e.mov(0, false);
    e.insert("甲");
    assert_eq!(
        e.navigation.folded(sub + 3).unwrap().start,
        section.start + 3
    );
    e.select(sub + 3, sub + 5);
    assert_eq!(e.navigation.fold_count(), 0);
    assert_eq!(e.fold_sections(), 2);
    e.mov(e.buf.len(), false);
    assert_eq!(e.navigation.fold_count(), 1);
    e.select_all();
    assert_eq!(e.navigation.fold_count(), 0);
    e.undo();
    assert_eq!(content(&e), s);
}
#[test]
fn unfinished_math_and_punctuation_do_not_require_quadratic_rescans() {
    let start = std::time::Instant::now();
    assert!(math_marks(&r"\(".repeat(200_000)).is_empty());
    assert!(math_marks(&r"\\[".repeat(150_000)).is_empty());
    let many = inline(&"\\".repeat(8192));
    assert_eq!(many.len(), 4096);
    let mut e = Editor::text("\\[\n".repeat(70_000));
    assert!(e.syntax.blocks.is_empty());
    e.mov(e.buf.len(), false);
    e.insert("\\]\n");
    assert_eq!(e.syntax.blocks.len(), 1);
    let marks = math_marks("前文 \\(无结尾\n下一行 \\(有结尾\\)，$x$");
    assert_eq!(marks.len(), 2);
    let quote = r"\\$x$ 与 \\\$5、\*星号\*，\\(x+y\\)";
    let equations = math_marks(quote);
    assert_eq!(
        equations
            .iter()
            .map(|m| &quote[m.inner.clone()])
            .collect::<Vec<_>>(),
        ["x", "x+y"]
    );
    println!("unfinished markup stress {:.3?}", start.elapsed());
}
#[test]
fn dense_file_keeps_rendering_beyond_global_outline_budget() {
    let start = std::time::Instant::now();
    let footer = "\n```mermaid\nflowchart LR\nA[写作]-->B[导出]\n```\n\n\\[\na+b\n\\]\n\n| 标题 | 说明 |\n| --- | --- |\n| 甲 | 乙 |\n";
    let text = format!(
        "{}{}{}",
        "# 关键词\n".repeat(120_000),
        "正文行\n".repeat(80_000),
        footer
    );
    let diagram = text.find("flowchart LR").unwrap();
    let mut editor = Editor::text(&text);
    editor.syntax.prepare_viewport(&editor.buf, diagram);
    assert!(matches!(
        editor.syntax.block(diagram).unwrap().kind,
        BlockKind::Mermaid
    ));
    editor.begin_scan();
    let global = Structure::scan(&editor.buf);
    assert!(global.truncated);
    editor.install_scan(0, global);
    editor.syntax.prepare_viewport(&editor.buf, diagram);
    assert!(matches!(
        editor.syntax.block(diagram).unwrap().kind,
        BlockKind::Mermaid
    ));
    let pos = text.find("写作").unwrap();
    editor.mov(pos, false);
    let mut times = vec![];
    for _ in 0..150 {
        let t = std::time::Instant::now();
        editor.insert("文");
        times.push(t.elapsed());
    }
    times.sort();
    assert!(matches!(
        editor.syntax.block(diagram).unwrap().kind,
        BlockKind::Mermaid
    ));
    let math = text.find("a+b").unwrap() + 450;
    assert!(matches!(
        editor.syntax.block(math).unwrap().kind,
        BlockKind::Math
    ));
    let cell = text.find("甲").unwrap() + 450;
    editor.mov(cell, false);
    assert!(editor.in_table());
    assert!(editor.table_next(false));
    assert_eq!(editor.selected(), "乙");
    println!(
        "120000 headings, total {:.3?}, keystroke p95={:.3?}",
        start.elapsed(),
        times[142]
    );
}
#[test]
fn smart_typing_fences_links_and_nested_pairs() {
    let mut e = Editor::text("");
    for text in ["（", "[", "“", "知识", "”", "]", "）"] {
        e.smart_type(text);
    }
    assert_eq!(content(&e), "（[“知识”]）");
    assert_eq!(e.sel.head, e.buf.len());
    e.smart_type("《");
    assert!(content(&e).ends_with("《》"));
    e.delete(false, false);
    assert_eq!(content(&e), "（[“知识”]）");
    e.smart_type("\\");
    e.smart_type("(");
    assert!(content(&e).ends_with(r"\("));
    e.select(0, "（[“知识”]）".len());
    assert!(!e.paste_link("https://example.com"));
    e.select("（[“".len(), "（[“知识".len());
    assert!(e.paste_link("https://example.com/wiki/item(1)"));
    assert!(content(&e).contains("[知识](https://example.com/wiki/item%281%29)"));
    e.undo();
    assert_eq!(e.selected(), "知识");
    for (open, close) in [
        ("```mermaid", "```"),
        ("~~~rust", "~~~"),
        ("$$", "$$"),
        (r"\[", r"\]"),
        (r"\\[", r"\\]"),
    ] {
        let mut e = Editor::new(Buffer::new(open), "\r\n", true);
        e.mov(open.len(), false);
        e.enter(false);
        assert_eq!(content(&e), format!("{open}\r\n\r\n{close}"));
        assert_eq!(e.sel.head, open.len() + 2);
        e.insert("x");
        assert!(e.syntax.block(e.sel.head).is_some());
        e.mov(e.buf.len(), false);
        e.enter(false);
        assert_eq!(content(&e), format!("{open}\r\nx\r\n{close}\r\n"));
    }
}
#[test]
fn moving_lines_preserves_newlines_ranges_and_multibyte_columns() {
    use rabbit_markdown::edit::LineCommand::*;
    for newline in ["\n", "\r\n"] {
        let text = ["开头", "第一行", "第二行", "尾"].join(newline);
        let mut e = Editor::new(Buffer::new(&text), newline, true);
        let a = text.find("第一行").unwrap();
        let b = text.find('尾').unwrap();
        e.select(b, a);
        e.lines(Up).unwrap();
        assert_eq!(
            content(&e),
            ["第一行", "第二行", "开头", "尾"].join(newline)
        );
        assert_eq!(e.selected(), &text[a..b]);
        e.lines(Down).unwrap();
        assert_eq!(content(&e), text);
        e.lines(Down).unwrap();
        assert_eq!(
            content(&e),
            ["开头", "尾", "第一行", "第二行"].join(newline)
        );
        e.undo();
        assert_eq!(content(&e), text);
        e.mov(a + 3, false);
        e.lines(Duplicate).unwrap();
        assert_eq!(
            content(&e),
            ["开头", "第一行", "第一行", "第二行", "尾"].join(newline)
        );
        assert_eq!(e.sel.head - e.current().start, 3);
        e.lines(Select).unwrap();
        assert_eq!(e.selected(), format!("第一行{newline}"));
        e.undo();
        assert_eq!(content(&e), text);
    }
}
#[test]
fn regex_search_respects_crlf_page_seams_and_named_groups() {
    use search::{Options, find_with};
    let prefix = "前".repeat(PAGE / 3 - 4);
    let text =
        format!("{prefix}\r\n条目 ABC-012：张三\r\n条目 ab-7：李四\r\nabc abc2 xcAbc。\r\n末行");
    let mut e = Editor::new(Buffer::new(text.clone()), "\r\n", true);
    let opt = Options {
        regex: true,
        ..Options::default()
    };
    let hits = find_with(
        &e.buf,
        r"^条目 ([A-Z]+)-(?<num>[0-9]+)：(.+)$",
        opt,
        || false,
    )
    .unwrap();
    assert_eq!(hits.ranges.len(), 2);
    let template = r"$3 / ${num} / $1 / $$\n";
    let changes = hits.replacements(&e.buf, 0..2, template, "\r\n").unwrap();
    assert_eq!(
        changes,
        ["张三 / 012 / ABC / $\r\n", "李四 / 7 / ab / $\r\n"]
    );
    assert!(hits.replacements(&e.buf, 0..1, "$missing", "\n").is_err());
    e.replace_series(&hits.ranges, |i| &changes[i]);
    assert!(content(&e).contains("张三 / 012 / ABC / $\r\n\r\n李四 / 7"));
    e.undo();
    assert_eq!(content(&e), text);
    let words = Options {
        word: true,
        ..Options::default()
    };
    assert_eq!(
        find_with(&e.buf, "Abc", words, || false)
            .unwrap()
            .ranges
            .len(),
        2
    );
    let words = Options {
        case_sensitive: true,
        ..words
    };
    assert_eq!(
        find_with(&e.buf, "Abc", words, || false)
            .unwrap()
            .ranges
            .len(),
        0
    );
    assert!(find_with(&e.buf, "[", opt, || false).is_err());
    let ends = find_with(&e.buf, r"$", opt, || false).unwrap();
    assert_eq!(ends.ranges.len(), 5);
    for end in &ends.ranges {
        assert!(end.is_empty());
        assert!(e.buf.byte(end.start).is_none_or(|c| c == b'\r'));
    }
    let none = find_with(&e.buf, ".", opt, || true).unwrap();
    assert!(none.ranges.is_empty());
}
#[test]
fn heading_fragment_resolution_and_inline_extensions() {
    let doc = "# 标题 *一*\n## 标题 一\n## A & B {#AB}\n### 2026 计划\n";
    let index = Structure::scan(&Buffer::new(doc));
    assert_eq!(
        index.heading_target("%E6%A0%87%E9%A2%98-%E4%B8%80"),
        Some(0)
    );
    assert_eq!(index.heading_target("标题-一-1"), doc.find("## 标题"));
    assert_eq!(index.heading_target("AB"), doc.find("## A"));
    assert_eq!(index.heading_target("2026-计划"), doc.find("### 2026"));
    let input = r"`x==y` ==亮点== 10^2^ H~2~O ~~删除~~ \==未标注==";
    let marks = inline(input);
    let one = |style| {
        marks
            .iter()
            .filter(|m| m.style == style)
            .map(|m| &input[m.inner.clone()])
            .collect::<Vec<_>>()
    };
    assert_eq!(one(Style::Highlight), ["亮点"]);
    assert_eq!(one(Style::Superscript), ["2"]);
    assert_eq!(one(Style::Subscript), ["2"]);
    assert_eq!(one(Style::Strike), ["删除"]);
}
#[test]
fn dollars_with_padding_do_not_pair_across_prices() {
    for s in [
        r"价格 $ 50 至 $ 80",
        r"$20 与 $30",
        r"$5 到 $10",
        r"`$ x^2 $` 和 \$1",
    ] {
        assert!(math_marks(s).is_empty(), "{s}");
    }
    for s in [
        r"$ x $",
        r"$ x^2 + y^2 $",
        r"$ \frac{2}{3}$",
        r"$$ x $$",
        r"\\[ x \\]",
    ] {
        assert_eq!(math_marks(s).len(), 1, "{s}");
    }
}
#[test]
fn rectangular_paste_grows_both_directions_and_undo_restores_exact_source() {
    use rabbit_markdown::edit::table::spreadsheet;
    let rows = "编号\t备注\t计数\r\n001\t\"一行\r\n二行\"\t2\r\n002\t\"a|b\"\t3\r\n";
    assert_eq!(
        spreadsheet(rows).unwrap(),
        "| 编号 | 备注 | 计数 |\n| --- | --- | --- |\n| 001 | 一行<br>二行 | 2 |\n| 002 | a\\|b | 3 |"
    );
    for tail in ["", "\r\n", "\r\n\r\n正文"] {
        let table = format!("| 首列 | 姓名 |\r\n| --- | ---: |\r\n| 保留 | 甲 |{tail}");
        let mut e = Editor::text(&table);
        e.mov(table.find("姓名").unwrap(), false);
        assert!(e.paste_table(rows).unwrap());
        assert_eq!(
            content(&e),
            format!(
                "| 首列 | 编号 | 备注 | 计数 |\r\n| --- | ---: | --- | --- |\r\n| 保留 | 001 | 一行<br>二行 | 2 |\r\n|  | 002 | a\\|b | 3 |{tail}"
            )
        );
        assert_eq!(e.selected(), "3");
        e.undo();
        assert_eq!(content(&e), table);
        assert!(e.paste_table("只有一行\t一列\n缺失").is_err());
        assert_eq!(content(&e), table);
    }
}

#[test]
fn html_tables_and_openui_blocks_scan_incrementally_and_respect_fences() {
    let doc = concat!(
        "# 复合结构\n\n",
        "<table>\n",
        "  <thead>\n",
        "    <tr><th rowspan=\"2\">模块</th><th colspan=\"2\">指标</th></tr>\n",
        "    <tr><th>Q1</th><th>Q2</th></tr>\n",
        "  </thead>\n",
        "  <tbody>\n",
        "    <tr><td>核心</td><td>120</td><td>150</td></tr>\n",
        "  </tbody>\n",
        "</table>\n\n",
        "```html\n",
        "<table><tr><td>代码围栏内不当作表格</td></tr></table>\n",
        "```\n\n",
        "```openui-lang\n",
        "root = Card([CardHeader(\"总览\"), TextContent(\"你好\")])\n",
        "```\n\n",
        "```openui-js\n",
        "const x = 1;\n",
        "```\n",
    );
    let mut e = Editor::text(doc);
    assert_eq!(e.syntax.blocks.len(), 4);
    assert!(matches!(e.syntax.blocks[0].kind, BlockKind::HtmlTable));
    assert!(matches!(e.syntax.blocks[1].kind, BlockKind::Code(_)));
    assert!(matches!(e.syntax.blocks[2].kind, BlockKind::OpenUi));
    assert!(matches!(e.syntax.blocks[3].kind, BlockKind::Code(_)));

    // Incremental edits inside and around HTML table & OpenUI fences must match full scan.
    let edits = [
        (doc.find("120").unwrap(), "999"),
        (doc.find("总览").unwrap(), "季度"),
        (0, "前置段落\n\n"),
        (
            doc.find("</table>").unwrap(),
            "\n<tr><td>新增</td><td>1</td><td>2</td></tr>\n",
        ),
    ];
    for (pos, ins) in edits {
        let pos = e.buf.floor(pos.min(e.buf.len()));
        e.replace(pos..pos, ins);
        let full = Structure::scan(&e.buf);
        assert_eq!(
            format!("{:?}", e.syntax.headings),
            format!("{:?}", full.headings)
        );
        assert_eq!(
            format!("{:?}", e.syntax.blocks),
            format!("{:?}", full.blocks)
        );
    }

    // Deleting closing </table> and restoring it keeps incremental scan exact.
    let text_now = content(&e);
    let close = text_now.rfind("</table>").unwrap();
    e.replace(close..close + "</table>".len(), "");
    assert_eq!(
        format!("{:?}", e.syntax.blocks),
        format!("{:?}", Structure::scan(&e.buf).blocks)
    );
    e.undo();
    assert_eq!(
        format!("{:?}", e.syntax.blocks),
        format!("{:?}", Structure::scan(&e.buf).blocks)
    );

    // Format::HtmlTable and Format::OpenUi insert valid blocks and undo cleanly.
    let mut fresh = Editor::text("正文");
    fresh.mov(fresh.buf.len(), false);
    fresh.format(Format::HtmlTable);
    assert!(content(&fresh).contains("<table>") && content(&fresh).contains("colspan=\"2\""));
    assert!(
        fresh
            .syntax
            .blocks
            .iter()
            .any(|b| matches!(b.kind, BlockKind::HtmlTable))
    );
    fresh.undo();
    assert_eq!(content(&fresh), "正文");

    fresh.format(Format::OpenUi);
    assert!(content(&fresh).contains("```openui"));
    assert!(
        fresh
            .syntax
            .blocks
            .iter()
            .any(|b| matches!(b.kind, BlockKind::OpenUi))
    );
    fresh.undo();
    assert_eq!(content(&fresh), "正文");
}

#[test]
fn markdown_table_cells_keep_math_pipes_intact_without_merging_prices() {
    use rabbit_markdown::syntax::{cells, unescape_table_math};

    fn split(line: &str) -> Vec<&str> {
        cells(line).into_iter().map(|r| &line[r]).collect()
    }

    assert_eq!(split("| 绝对值 | $|x|$ |"), vec!["绝对值", "$|x|$"]);
    assert_eq!(
        split(r"| 绝对值与条件概率 | $|x|$ 与 $P(A|B) = \frac{P(A \cap B)}{P(B)}$ | 价格 $50 |"),
        vec![
            "绝对值与条件概率",
            r"$|x|$ 与 $P(A|B) = \frac{P(A \cap B)}{P(B)}$",
            "价格 $50"
        ]
    );
    assert_eq!(
        split(r"| 转义与范数 | $\|x\|$ 与 $\\|x\\|_2$ | 欧氏范数 |"),
        vec!["转义与范数", r"$\|x\|$ 与 $\\|x\\|_2$", "欧氏范数"]
    );
    assert_eq!(
        split(r"| 条件概率 | $P(A|B) = \frac{P(A \cap B)}{P(B)}$ |"),
        vec!["条件概率", r"$P(A|B) = \frac{P(A \cap B)}{P(B)}$"]
    );
    assert_eq!(split("| 条件 | $P(A | B)$ |"), vec!["条件", "$P(A | B)$"]);
    assert_eq!(
        split(r"| 集合 | $\{x | x > 0\}$ |"),
        vec!["集合", r"$\{x | x > 0\}$"]
    );
    assert_eq!(
        split(r"| 增广 | $\begin{array}{c|c} 1 & 2 \\ 3 & 4 \end{array}$ |"),
        vec!["增广", r"$\begin{array}{c|c} 1 & 2 \\ 3 & 4 \end{array}$"]
    );
    assert_eq!(split("| 范数 | $||x||_2$ |"), vec!["范数", "$||x||_2$"]);
    assert_eq!(split(r"| 转义 | $\|x\|$ |"), vec!["转义", r"$\|x\|$"]);
    assert_eq!(
        split(r"| 双竖线 | $\\|x\\|_2$ |"),
        vec!["双竖线", r"$\\|x\\|_2$"]
    );
    assert_eq!(
        split("| 块级 | $$|x| + |y|$$ |"),
        vec!["块级", "$$|x| + |y|$$"]
    );
    assert_eq!(
        split(r"| 括号 | \(P(A|B)\) | \[|x|\] |"),
        vec!["括号", r"\(P(A|B)\)", r"\[|x|\]"]
    );
    assert_eq!(split("| 空格公式 | $ |x| $ |"), vec!["空格公式", "$ |x| $"]);
    assert_eq!(
        split("| 相邻 | $|x|$$|y|$ | 尾 |"),
        vec!["相邻", "$|x|$$|y|$", "尾"]
    );
    assert_eq!(split("|$|x|$|$|y|$|"), vec!["$|x|$", "$|y|$"]);
    assert_eq!(split("| 代码 | ``a`b|c`` |"), vec!["代码", "``a`b|c``"]);

    // Prices across cells must never merge into a fake math formula.
    assert_eq!(split("| 价格 | $50 | $80 |"), vec!["价格", "$50", "$80"]);
    assert_eq!(split("| 价格 | $50 | $x$ |"), vec!["价格", "$50", "$x$"]);
    assert_eq!(
        split("| 价格 | $50 (USD) | $x$ |"),
        vec!["价格", "$50 (USD)", "$x$"]
    );
    assert_eq!(
        split("| 价格 | $50 + tax | $x$ |"),
        vec!["价格", "$50 + tax", "$x$"]
    );
    assert_eq!(split("|$50|$x$|"), vec!["$50", "$x$"]);
    assert_eq!(
        split("| 价格 | $ 50 | $ x $ |"),
        vec!["价格", "$ 50", "$ x $"]
    );
    assert_eq!(split("| 未闭合 | $x | y |"), vec!["未闭合", "$x", "y"]);

    assert_eq!(unescape_table_math("|x|"), "|x|");
    assert_eq!(unescape_table_math(r"\|x\|"), "|x|");
    assert_eq!(unescape_table_math(r"\\|x\\|"), r"\|x\|");
    assert_eq!(
        unescape_table_math(r"\begin{array}{c\|c} a & b \end{array}"),
        r"\begin{array}{c|c} a & b \end{array}"
    );

    // Table navigation and HTML table starting with display math delimiter on same line.
    let mut e = Editor::text("| 名称 | 公式 |\n| --- | --- |\n| 绝对值 | $|x|$ |\n");
    e.mov(content(&e).find("绝对值").unwrap(), false);
    assert!(e.table_next(false));
    assert_eq!(e.selected(), "$|x|$");

    let html_with_display = Editor::text("<table><tr><td>$$\nx+1\n$$</td></tr></table>\n");
    assert_eq!(html_with_display.syntax.blocks.len(), 1);
    assert!(matches!(
        html_with_display.syntax.blocks[0].kind,
        BlockKind::HtmlTable
    ));
}
